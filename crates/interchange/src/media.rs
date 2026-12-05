//! Finding the media a document refers to: by absolute path, then by name, reel and timing among the project's media, then in the caller's
//! search roots. What is not found becomes an offline item with everything the document says about it, so the edit survives.
use crate::ImportOptions;
use crate::build::sane_rate;
use crate::clock::convert_label;
use crate::exact::LIMIT;
use crate::notes::Notes;
use pn_base::*;
use pn_model::*;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What source times of a document count from.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Timing {
    /// The first frame of the file.
    #[default]
    Start,
    /// `Source::start_tc`, which is a timecode and not necessarily the file's first frame (EDL, ALE).
    Timecode,
    /// Not stated: file start or timecode, whichever fits the media (OTIO without an available range).
    Unstated,
}
/// A source as a document describes it. Empty or None = not stated.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Source {
    /// Absolute path.
    pub path: String,
    /// File or clip name.
    pub name: String,
    pub reel: String,
    pub timing: Timing,
    pub start_tc: Option<i64>,
    pub tc_rate: Option<FrameRate>,
    pub drop: bool,
    pub duration: Option<Time>,
    /// Range of source times used by the clips.
    pub used: Option<(Time, Time)>,
    pub rate: Option<FrameRate>,
    pub size: Option<(u32, u32)>,
    pub still: bool,
    /// Streams the clips use.
    pub video_streams: u32,
    pub audio_streams: u32,
    /// Channels of each audio stream, as far as stated.
    pub channels: Vec<u32>,
    pub sample_rate: u32,
    pub meta: Vec<(String, String)>,
    /// Pounce's own description, from a document Pounce wrote.
    pub item: Option<MediaItem>,
}
impl Source {
    /// Extends the used range by [a, b).
    pub fn uses(&mut self, a: Time, b: Time) {
        let (a, b) = (a.min(b), a.max(b));
        self.used = Some(self.used.map_or((a, b), |u| (u.0.min(a), u.1.max(b))));
    }
    fn file(&self) -> &str {
        if self.path.is_empty() { &self.name } else { file_name(&self.path) }
    }
    /// Adds what another description of the same file knows.
    fn absorb(&mut self, o: Source) {
        if let Some((a, b)) = o.used {
            self.uses(a, b);
        }
        self.video_streams = self.video_streams.max(o.video_streams);
        self.audio_streams = self.audio_streams.max(o.audio_streams);
        self.duration = self.duration.max(o.duration);
        self.item = self.item.take().or(o.item);
        if self.start_tc.is_none() {
            (self.start_tc, self.tc_rate, self.drop) = (o.start_tc, o.tc_rate, o.drop);
        }
        self.rate = self.rate.or(o.rate);
        self.size = self.size.or(o.size);
        self.still |= o.still;
        self.sample_rate = self.sample_rate.max(o.sample_rate);
        if self.channels.len() < o.channels.len() {
            self.channels = o.channels;
        }
        self.meta.extend(o.meta);
    }
    /// A path names a file; without one, everything that tells sources apart does.
    fn key(&self) -> String {
        if !self.path.is_empty() {
            return format!("{}\n{:?}", self.path, self.timing);
        }
        let tc = self.start_tc.filter(|_| self.timing != Timing::Timecode);
        format!("\n{}\n{}\n{:?}\n{tc:?}", self.name, self.reel, self.timing)
    }
}
/// Media the document names but nothing was found for.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Unresolved {
    /// The offline item created in its place.
    pub media: Id,
    pub name: String,
    pub path: String,
}
/// A resolved source: add `shift` to the document's source times.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Found {
    pub id: Id,
    pub shift: Time,
}

/// The sources of one document, each described once.
#[derive(Debug, Default)]
pub(crate) struct Sources {
    list: Vec<Source>,
    index: HashMap<String, usize>,
}
impl Sources {
    /// Handle (1-based) of a source; descriptions of the same file are merged.
    pub fn add(&mut self, s: Source) -> Id {
        let key = s.key();
        let i = match self.index.get(&key) {
            Some(&i) => {
                self.list[i].absorb(s);
                i
            }
            None => {
                self.index.insert(key, self.list.len());
                self.list.push(s);
                self.list.len() - 1
            }
        };
        i as Id + 1
    }
    pub fn resolve(self, p: &mut Project, opts: &ImportOptions, notes: &mut Notes) -> Resolution {
        let mut r = Resolver { opts, media: Index::new(p), roots: None, out: Resolution::default() };
        for s in &self.list {
            let found = r.resolve(p, s, notes);
            r.out.found.push(found);
        }
        r.out
    }
}
#[derive(Debug, Default)]
pub(crate) struct Resolution {
    found: Vec<Found>,
    pub created: Vec<Id>,
    pub unresolved: Vec<Unresolved>,
}
impl Resolution {
    pub fn get(&self, handle: Id) -> Option<Found> {
        self.found.get((handle as usize).checked_sub(1)?).copied()
    }
}

/// Files visited and folder depth below the search roots.
const MAX_FILES: usize = 200_000;
const MAX_DEPTH: u32 = 16;
struct Resolver<'a> {
    opts: &'a ImportOptions<'a>,
    media: Index,
    /// Built on first use.
    roots: Option<Roots>,
    out: Resolution,
}
/// The project's media by everything they are found by.
#[derive(Default)]
struct Index {
    path: HashMap<String, Id>,
    /// Lower-case names with and without extension.
    name: HashMap<String, Vec<Id>>,
    reel: HashMap<String, Vec<Id>>,
    /// Device and file number, read on first use.
    file: Option<HashMap<(u64, u64), Id>>,
}
impl Index {
    fn new(p: &Project) -> Index {
        let mut x = Index::default();
        for m in p.media.values() {
            if !m.path.is_empty() {
                x.path.entry(m.path.clone()).or_insert(m.id);
            }
            for n in [file_name(&m.path), &m.name].into_iter().flat_map(name_keys) {
                x.name.entry(n).or_default().push(m.id);
            }
            for r in reels(m) {
                x.reel.entry(reel_key(&r)).or_default().push(m.id);
            }
        }
        x
    }
    /// The item at a path, also under another spelling of it (symbolic link, letter case, Unicode form).
    fn at(&mut self, p: &Project, path: &str) -> Option<Id> {
        if path.is_empty() {
            return None;
        }
        if let Some(id) = self.path.get(path) {
            return Some(*id);
        }
        let mine = file_number(path)?;
        let all = self.file.get_or_insert_with(|| p.media.values().rev().filter_map(|m| Some((file_number(&m.path)?, m.id))).collect());
        all.get(&mine).copied()
    }
    /// Ids in order that may have one of the names or the reel.
    fn candidates(&self, s: &Source) -> BTreeSet<Id> {
        let names = [s.file(), &s.name].into_iter().flat_map(name_keys).filter_map(|n| self.name.get(&n));
        let reels = Some(normal_reel(&s.reel)).filter(|r| !r.is_empty()).and_then(|r| self.reel.get(&reel_key(&r)));
        names.chain(reels).flatten().copied().collect()
    }
}
fn file_number(path: &str) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| (m.dev(), m.ino()))
}
fn name_keys(name: &str) -> Vec<String> {
    let full = sys::nfc(name.trim()).to_lowercase();
    let stem = file_stem(&full).to_string();
    if full.is_empty() {
        vec![]
    } else if stem == full {
        vec![full]
    } else {
        vec![full, stem]
    }
}
fn normal_reel(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_uppercase()
}
/// Reel names are cut to eight characters in EDLs.
const REEL_LEN: usize = 8;
fn reel_key(r: &str) -> String {
    r.chars().take(REEL_LEN).collect()
}
fn reels(m: &MediaItem) -> Vec<String> {
    let mut v: Vec<String> =
        [m.info.reel.as_str(), file_stem(&m.path), file_stem(&m.name)].iter().map(|s| normal_reel(s)).filter(|r| !r.is_empty()).collect();
    v.sort();
    v.dedup();
    v
}
/// A reel as documents name it, short (it is no file's name).
pub(crate) fn reel_name(reel: &str) -> String {
    format!("\n{}", reel_key(&normal_reel(reel)))
}
/// The reels that media with a timecode are found by.
pub(crate) fn reel_names(m: &MediaItem) -> Vec<String> {
    if m.info.start_tc.is_some() { reels(m).iter().map(|r| reel_name(r)).collect() } else { vec![] }
}
/// Files below the search folders by lower-case name and by name without extension.
#[derive(Default)]
struct Roots {
    name: HashMap<String, Vec<PathBuf>>,
    stem: HashMap<String, Vec<PathBuf>>,
}
impl Resolver<'_> {
    fn resolve(&mut self, p: &mut Project, s: &Source, notes: &mut Notes) -> Found {
        if let Some(id) = self.media.at(p, &s.path) {
            if judge(&p.media[&id].info, s).is_none() {
                notes.assumed("the media at the stated path is not the recording the document describes: it is used", &s.path)
            }
            return Found { id, shift: shift(s, &p.media[&id].info, false) };
        }
        if !s.path.is_empty() && Path::new(&s.path).is_file() {
            return self.create(p, s, s.path.clone(), notes);
        }
        if let Some(m) = self.in_project(p, s, notes) {
            return Found { id: m.id, shift: shift(s, &m.info, true) };
        }
        if let Some(path) = self.in_roots(s, notes) {
            if let Some(id) = self.media.at(p, &path) {
                return Found { id, shift: shift(s, &p.media[&id].info, true) };
            }
            return self.create(p, s, path, notes);
        }
        let mut item = describe(s);
        item.bin = self.opts.bin;
        item.offline = true;
        let found = self.add(p, s, item);
        let m = &p.media[&found.id];
        self.out.unresolved.push(Unresolved { media: m.id, name: m.name.clone(), path: m.path.clone() });
        found
    }
    fn add(&mut self, p: &mut Project, s: &Source, mut item: MediaItem) -> Found {
        sound(&mut item.info);
        let by_name = item.path != s.path;
        let id = p.add_media(item);
        self.out.created.push(id);
        let path = &p.media[&id].path;
        if !path.is_empty() {
            self.media.path.entry(path.clone()).or_insert(id);
        }
        Found { id, shift: shift(s, &p.media[&id].info, by_name) }
    }
    /// A new item for a file on disk.
    fn create(&mut self, p: &mut Project, s: &Source, path: String, notes: &mut Notes) -> Found {
        let mut item = MediaItem { bin: self.opts.bin, ..describe(s) };
        match self.opts.probe.map(|f| f(Path::new(&path))) {
            Some(Ok(info)) => item.info = info,
            Some(Err(e)) => {
                notes.assumed("media could not be probed: its properties are taken from the document", format!("{path}: {e:#}"))
            }
            None => notes.assumed("media not probed: its properties are taken from the document", &path),
        }
        if item.name.is_empty() {
            item.name = file_name(&path).into();
        }
        item.path = path;
        self.add(p, s, item)
    }
    fn in_project<'p>(&self, p: &'p Project, s: &Source, notes: &mut Notes) -> Option<&'p Arc<MediaItem>> {
        let named = |m: &MediaItem| {
            same_name(file_name(&m.path), s.file())
                || same_name(&m.name, s.file())
                || (!s.name.is_empty() && (same_name(&m.name, &s.name) || same_name(file_name(&m.path), &s.name)))
        };
        // a reel alone says nothing; with a timecode inside the media it does
        let reeled = |m: &MediaItem| !s.reel.is_empty() && s.start_tc.is_some() && m.info.start_tc.is_some() && same_reel(m, &s.reel);
        let all = self.media.candidates(s).into_iter().filter_map(|id| p.media_item(id));
        let (mut hits, mut others) = (vec![], vec![]);
        for m in all.filter(|m| named(m) || reeled(m)) {
            match judge(&m.info, s) {
                Some(fit) => hits.push(((fit.score, common_tail(Path::new(&m.path), &s.path)), fit, m)),
                None => others.push(m),
            }
        }
        // stable: equal scores keep id order
        hits.sort_by_key(|h| std::cmp::Reverse(h.0));
        if hits.len() > 1 && hits[0].0 == hits[1].0 {
            notes.assumed(
                "several media items match equally: the first is used",
                format!("{}: media {} and {}", s.file(), hits[0].2.id, hits[1].2.id),
            );
        }
        let Some(&((_, tail), fit, m)) = hits.first() else {
            if let Some(m) = others.first() {
                notes.assumed(
                    "media of the same name is another recording (timecode, length or size differ): not used",
                    format!("{}: media {} {}", s.file(), m.id, m.path),
                )
            }
            return None;
        };
        // the same file in the same folder is as good as its timecode
        if !fit.known && tail < 2 {
            notes.assumed("media found by its name alone: nothing else says that it is the same recording", format!("{}: media {} {}", s.file(), m.id, m.path))
        }
        Some(m)
    }
    fn in_roots(&mut self, s: &Source, notes: &mut Notes) -> Option<String> {
        if self.opts.search_roots.is_empty() || s.file().is_empty() {
            return None;
        }
        let roots = self.roots.get_or_insert_with(|| index_roots(&self.opts.search_roots, notes));
        let name = sys::nfc(s.file()).to_lowercase();
        let mut hits: Vec<&PathBuf> = roots.name.get(&name).into_iter().flatten().collect();
        if hits.is_empty() && file_ext(&name).is_empty() {
            hits = roots.stem.get(&name).into_iter().flatten().collect();
        }
        let mut scored: Vec<((i32, usize), bool, &PathBuf)> = vec![];
        for f in hits {
            let tail = common_tail(f, &s.path);
            match self.opts.probe.map(|probe| probe(f)) {
                Some(Ok(info)) => scored.extend(judge(&info, s).map(|fit| ((fit.score, tail), fit.known || tail > 1, f))),
                Some(Err(_)) => {}
                None => scored.push(((0, tail), tail > 1, f)),
            }
        }
        scored.sort_by_key(|x| std::cmp::Reverse(x.0));
        let &(best, known, first) = scored.first()?;
        if let Some((_, _, second)) = scored.get(1).filter(|x| x.0 == best) {
            notes.assumed("several files match equally: the first is used", format!("{} and {}", first.display(), second.display()));
        } else if !known {
            notes.assumed("media found by its name alone: nothing else says that it is the same recording", first.display());
        }
        Some(first.to_string_lossy().into_owned())
    }
}
fn same_name(a: &str, b: &str) -> bool {
    let (a, b) = (sys::nfc(a.trim()).to_lowercase(), sys::nfc(b.trim()).to_lowercase());
    !a.is_empty() && (a == b || (file_ext(&a).is_empty() != file_ext(&b).is_empty() && file_stem(&a) == file_stem(&b)))
}
fn same_reel(m: &MediaItem, reel: &str) -> bool {
    let want = normal_reel(reel);
    !want.is_empty() && reels(m).iter().any(|r| *r == want || (want.len() >= REEL_LEN && r.starts_with(&want)))
}
/// What the timecodes of the document and of a file say about each other.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Clock {
    /// One of them has none (00:00:00:00 is what files without one say).
    Unknown,
    Same,
    /// Different, but the used range lies inside: another cut of the same camera original.
    Inside,
    Other,
}
fn clock(info: &MediaInfo, s: &Source, slack: Time) -> Clock {
    let own = info.start_tc.filter(|n| *n > 0).zip(info.tc_rate.or(info.video.first().map(|v| v.rate)));
    let Some((n, r)) = own else { return Clock::Unknown };
    let inside = |(a, b): (Time, Time), d: Time| (a + d).0 >= -slack.0 && (info.duration.0 <= 0 || b + d <= info.duration + slack);
    match s.timing {
        Timing::Start => {
            let Some(tc) = s.start_tc.filter(|n| *n > 0) else { return Clock::Unknown };
            let rate = s.tc_rate.or(s.rate).unwrap_or(r);
            let start = if r == rate { n } else { convert_label(n, r, info.drop_frame, rate) };
            let d = rate.from_frame(tc) - rate.from_frame(start);
            // a rate that is none of the timecode's (variable frame rates) gives the same moment another label: the moment counts too
            let moment = rate.from_frame(tc) - r.from_frame(n);
            let d = if moment.abs() < d.abs() && r.nominal() == rate.nominal() { moment } else { d };
            match s.used.or(s.duration.map(|d| (Time::ZERO, d))) {
                _ if d.abs() <= slack => Clock::Same,
                Some(u) if inside(u, d) => Clock::Inside,
                _ => Clock::Other,
            }
        }
        // source times are timecodes: where they point tells
        _ => match s.used.zip(Some(shift(s, info, true))) {
            Some((u, d)) if d.0 != 0 && inside(u, d) => Clock::Inside,
            Some((_, d)) if d.0 != 0 && s.timing == Timing::Timecode => Clock::Other,
            _ => Clock::Unknown,
        },
    }
}
/// How well a candidate fits.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Fit {
    score: i32,
    /// Something besides the name says that it is the same recording.
    known: bool,
}
/// None = it contradicts what the document says. Cameras start every card with the same names, so a name proves nothing.
fn judge(info: &MediaInfo, s: &Source) -> Option<Fit> {
    let mut fit = Fit { score: 0, known: false };
    let slack = Time::SECOND / 10 + info.video.first().map_or(Time::ZERO, |v| v.rate.frame_dur() * 2);
    let shifted = s.used.map(|(a, b)| (a + shift(s, info, true), b + shift(s, info, true)));
    let fits = |t: Time| t.0 >= -slack.0 && t <= info.duration + slack;
    let tc = clock(info, s, slack);
    match tc {
        Clock::Other => return None,
        Clock::Same => (fit.score, fit.known) = (8, true),
        Clock::Inside => (fit.score, fit.known) = (4, true),
        Clock::Unknown => {}
    }
    let size = s.size.zip(info.video.first().map(|v| (v.width, v.height))).filter(|(a, b)| a.0 > 0 && b.0 > 0).map(|(a, b)| a == b);
    match s.duration.filter(|d| d.0 > 0 && info.duration.0 > 0 && !info.is_still()) {
        Some(d) if (d - info.duration).abs() <= slack => {
            fit.score += 4;
            fit.known = true
        }
        Some(_) if !shifted.is_some_and(|(a, b)| fits(a) && fits(b)) => return None,
        // another length, and no timecode that explains it: another recording. Containers and streams may disagree by a little
        Some(d) if tc == Clock::Unknown && (size == Some(false) || (d - info.duration).abs() > Time::SECOND.max(d / 50)) => return None,
        None if info.duration.0 > 0
            && !info.is_still()
            && s.timing == Timing::Timecode
            && !shifted.is_none_or(|(a, b)| fits(a) && fits(b)) =>
        {
            return None;
        }
        _ => {}
    }
    if !s.reel.is_empty() && !info.reel.is_empty() {
        let same = s.reel.eq_ignore_ascii_case(&info.reel);
        fit.score += if same { 2 } else { -1 };
        fit.known |= same
    }
    fit.score += 2 * (size == Some(true)) as i32;
    if let (Some(rate), Some(v)) = (s.rate, info.video.first()) {
        fit.score += (rate == v.rate) as i32;
    }
    Some(fit)
}
/// What to add to the document's source times to get times of this media. `by_name`: the file may be another cut of the same camera original,
/// which its timecode tells.
fn shift(s: &Source, info: &MediaInfo, by_name: bool) -> Time {
    let own = info.start_tc.zip(info.tc_rate.or(info.video.first().map(|v| v.rate)));
    let start = |rate: FrameRate| own.map_or(0, |(n, r)| if r == rate { n } else { convert_label(n, r, info.drop_frame, rate) });
    let rate = s.tc_rate.or(s.rate).or(own.map(|o| o.1)).unwrap_or_default();
    match s.timing {
        Timing::Timecode => rate.from_frame(s.start_tc.unwrap_or(0)) - rate.from_frame(start(rate)),
        Timing::Unstated => {
            let t0 = rate.from_frame(start(rate));
            match s.used {
                Some((a, _)) if t0.0 > 0 && a >= t0 => -t0,
                _ => Time::ZERO,
            }
        }
        Timing::Start if by_name => {
            let Some((tc, _)) = s.start_tc.zip(own) else { return Time::ZERO };
            let d = rate.from_frame(tc) - rate.from_frame(start(rate));
            let inside = s.used.is_some_and(|(a, b)| (a + d).0 >= 0 && (info.duration.0 <= 0 || b + d <= info.duration));
            if inside { d } else { Time::ZERO }
        }
        Timing::Start => Time::ZERO,
    }
}
/// Values that no arithmetic overflows on, whatever a document says.
fn sound(i: &mut MediaInfo) {
    i.duration = i.duration.clamp(Time::ZERO, LIMIT);
    i.start_tc = i.start_tc.filter(|n| n.unsigned_abs() < 1 << 40);
    i.tc_rate = i.tc_rate.filter(|r| sane_rate(*r));
    for v in &mut i.video {
        if !sane_rate(v.rate) {
            v.rate = FrameRate::default();
        }
        v.duration = v.duration.clamp(Time::ZERO, LIMIT);
    }
    for a in &mut i.audio {
        a.channels = a.channels.clamp(1, 1024);
        a.duration = a.duration.clamp(Time::ZERO, LIMIT);
    }
}
/// A media item made from the document alone.
fn describe(s: &Source) -> MediaItem {
    let mut m = s.item.clone().unwrap_or_default();
    m.id = 0;
    m.path = s.path.clone();
    if m.name.is_empty() {
        m.name = if !s.path.is_empty() {
            file_name(&s.path).into()
        } else if !s.name.is_empty() {
            s.name.clone()
        } else {
            s.reel.clone()
        };
    }
    let i = &mut m.info;
    let used_end = s.used.map_or(Time::ZERO, |u| u.1);
    let (tc, base) = match s.timing {
        // a start this late is a timecode, not an hour of unused media
        Timing::Unstated => s.used.filter(|u| u.0 >= Time::SECOND * 3600).map_or((None, Time::ZERO), |u| {
            let hour = u.0.0 / (FLICKS * 3600) * 3600;
            let rate = s.rate.unwrap_or_default();
            let frame = hour * rate.nominal();
            (Some(frame), rate.from_frame(frame))
        }),
        _ => (s.start_tc, Time::ZERO),
    };
    if i.duration.0 <= 0 {
        i.duration = s.duration.unwrap_or(used_end - base).max(used_end - base).max(Time::ZERO);
    }
    if i.start_tc.is_none() && tc.is_some() {
        (i.start_tc, i.tc_rate, i.drop_frame) = (tc, s.tc_rate.or(s.rate), s.drop);
    }
    if i.reel.is_empty() {
        i.reel = s.reel.clone();
    }
    for (k, v) in &s.meta {
        i.meta.entry(k.clone()).or_insert_with(|| v.clone());
    }
    let rate = s.rate.unwrap_or_default();
    while i.video.len() < s.video_streams.min(64) as usize {
        let (width, height) = s.size.unwrap_or_default();
        let frames = if s.still { 1 } else { rate.to_frame_round(i.duration) };
        let codec = if s.still { "image" } else { "" };
        i.video.push(VideoStream {
            track: i.video.len() as u32,
            codec: codec.into(),
            width,
            height,
            coded_w: width,
            coded_h: height,
            par: 1.0,
            rate,
            frames,
            duration: i.duration,
            ..Default::default()
        });
    }
    while i.audio.len() < s.audio_streams.min(64) as usize {
        let n = i.audio.len();
        let channels = s.channels.get(n).copied().unwrap_or(2).clamp(1, 64);
        let sample_rate = if s.sample_rate > 0 { s.sample_rate } else { 48000 };
        i.audio.push(AudioStream { track: n as u32, channels, sample_rate, duration: i.duration, ..Default::default() });
    }
    m
}
fn common_tail(f: &Path, path: &str) -> usize {
    f.components().rev().zip(Path::new(path).components().rev()).take_while(|(a, b)| a == b).count()
}
fn index_roots(roots: &[PathBuf], notes: &mut Notes) -> Roots {
    let mut out = Roots::default();
    let mut todo: Vec<(PathBuf, u32)> = roots.iter().rev().map(|r| (r.clone(), 0)).collect();
    let mut count = 0;
    while let Some((dir, depth)) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            if depth == 0 {
                notes.dropped("a search folder cannot be read", dir.display());
            }
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).collect();
        entries.sort_by_key(|e| e.file_name());
        let mut dirs = vec![];
        for e in entries {
            // symbolic links are not followed, so a link cannot make the walk endless
            match e.file_type() {
                Ok(t) if t.is_dir() && depth < MAX_DEPTH => dirs.push((e.path(), depth + 1)),
                Ok(t) if t.is_file() => {
                    count += 1;
                    let name = sys::nfc(&e.file_name().to_string_lossy()).to_lowercase();
                    out.stem.entry(file_stem(&name).into()).or_default().push(e.path());
                    out.name.entry(name).or_default().push(e.path());
                }
                _ => {}
            }
        }
        todo.extend(dirs.into_iter().rev());
        if count > MAX_FILES {
            notes.dropped("search folders hold too many files: the rest was not searched", dir.display());
            break;
        }
    }
    out
}
#[cfg(test)]
mod accents {
    /// Disks and other applications write accents in one sign or in two.
    #[test]
    fn a_name_is_one_however_it_is_written() {
        assert!(super::same_name("cafe\u{301}.mov", "Caf\u{e9}.mov") && super::same_name("\u{304b}\u{3099}", "\u{304c}"));
        assert_eq!(super::name_keys("cafe\u{301}.mov"), super::name_keys("caf\u{e9}.MOV"));
        assert!(!super::same_name("cafe.mov", "caf\u{e9}.mov"));
    }
}
