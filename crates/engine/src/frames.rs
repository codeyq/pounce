//! Frame server: maps `Need`s from render plans to decoded frames through shared `VideoSource`s.
//!
//! Whoever uses frames for longer has a `Reader`: its own read-ahead windows, its urgency, and the sources it works with, which stay open while it
//! does. What cannot be had, and frames that are not what the file should hold, come back as `FrameFault`s next to the frames.
//!
//! A playhead that rests has the next pictures made and their files held open for a while (`Hold`), so that playing starts on time. That never
//! keeps a card or a server busy: files that are not on the internal disk are closed about two seconds after the last picture, and the start of
//! playing from them can be late by what opening and decoding from the key frame take. `release` closes at once.
use crate::files::VolumeKind;
use parking_lot::Mutex;
use pn_base::*;
use pn_media::*;
use pn_model::{Decode, Develop};
use pn_render::{Frames, Need, Plan};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

type Key = (String, u32, OpenOptions);
/// A source that could not be opened is tried again after this time (permissions change, disks come back, decoders become free).
const RETRY: Duration = Duration::from_secs(2);
/// How often the date of an open file is looked at.
const LOOK: Duration = Duration::from_millis(500);
/// Sources nobody asked for this long are closed.
const IDLE: Duration = Duration::from_secs(60);
/// A reader keeps its sources this long after it last used them.
const KEEP: Duration = Duration::from_secs(10);

/// One frame that is not there, or not what it should be.
#[derive(Clone, Debug)]
pub struct FrameFault {
    pub media: Id,
    pub clip: Id,
    pub path: String,
    pub pictures: Pictures,
    /// Frame of the source; -1 when it could not be opened.
    pub frame: i64,
    pub fault: Fault,
    pub text: String,
    /// A neighbour stands in for it.
    pub shown: bool,
}
impl FrameFault {
    /// It may be over in a moment.
    pub fn passing(&self) -> bool {
        self.fault.of_file() || matches!(self.fault, Fault::Late | Fault::Decoder | Fault::Unavailable)
    }
    /// Nothing is wrong with the file: the picture is not there yet.
    pub fn late(&self) -> bool {
        matches!(self.fault, Fault::Late | Fault::Unavailable)
    }
}
/// What a plan needs, as far as it could be had.
#[derive(Default)]
pub struct FrameSet {
    frames: HashMap<(String, u32, OpenOptions, i64), FrameRef>,
    pub faults: Vec<FrameFault>,
}
/// What is known about the pictures of a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    /// It could not be read the last time.
    pub unreadable: Option<String>,
    /// Media time of what cannot be decoded.
    pub damage: Vec<(Time, Time)>,
}
/// For which files, and for how long, a resting playhead keeps pictures and decoders ready.
pub struct Hold {
    /// Where a file is. Only what is on the internal disk is held.
    pub volume: Box<dyn Fn(&Path) -> VolumeKind + Send + Sync>,
    /// They are let go of after this long; the files are closed two seconds later.
    pub kept: Duration,
    /// The Mac has no power to spare: nothing is held.
    pub strained: Box<dyn Fn() -> bool + Send + Sync>,
}
impl Default for Hold {
    /// Whoever does not know its volumes treats every file as one that may be pulled out.
    fn default() -> Hold {
        Hold { volume: Box::new(|_| VolumeKind::External), kept: Duration::from_secs(28), strained: Box::new(|| false) }
    }
}
impl Hold {
    pub fn may(&self, f: &Path) -> bool {
        (self.volume)(f) == VolumeKind::Internal
    }
}
/// What is held for playheads that rest.
#[derive(Default)]
struct Rests {
    /// Grows when something had to be let go of: what was begun before is not renewed.
    rev: u64,
    /// The application is in the background.
    away: bool,
    /// By reader.
    by: HashMap<u64, Vec<Ahead>>,
}
#[derive(Default)]
pub struct FrameServer {
    hold: Mutex<Arc<Hold>>,
    rests: Mutex<Rests>,
    open: Mutex<HashMap<Key, Opened>>,
    /// What was logged lately.
    told: Mutex<HashMap<(String, Fault), Instant>>,
    /// By path and stream; outlives the sources. The stamp tells whether it is about the file that is there now.
    health: Mutex<HashMap<(String, Pictures, u32), (Option<Stamp>, Known)>>,
    /// Told when another file lies under the path of a source than the one that was open.
    replaced: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    health_rev: AtomicU64,
    /// What is wrong with this Mac is told there.
    machine: std::sync::OnceLock<Arc<crate::health::Health>>,
    readers: AtomicU64,
    /// Parts of vector graphics that were drawn for the player, or are being drawn.
    parts: Arc<Mutex<HashMap<Key, Drawn>>>,
    /// A file whose pictures come from a live input.
    live: Mutex<Option<(String, Arc<dyn VideoSource>)>>,
    any_live: std::sync::atomic::AtomicBool,
}
struct Drawn {
    /// (The source as well: who waits for it finds it by that.)
    f: Option<(Arc<dyn VideoSource>, FrameRef)>,
    busy: bool,
    used: Instant,
}
struct Opened {
    src: Result<Arc<dyn VideoSource>, (Fault, String)>,
    at: Instant,
    used: Instant,
    looked: Instant,
    stamp: Option<Stamp>,
}
/// Who asks: urgency, the namespace of read-ahead windows, when to give up.
#[derive(Copy, Clone)]
struct Who<'a> {
    prio: Priority,
    id: u64,
    limit: Duration,
    stop: Option<&'a dyn Fn() -> bool>,
}
/// The viewer and everything else that runs for a person who waits.
const PERSON: Who = Who { prio: Priority::Interactive, id: 0, limit: Duration::from_secs(20), stop: None };

/// How the pictures of a need are opened.
fn read_as(n: &Need) -> OpenOptions {
    OpenOptions { downscale: n.scale, decode: n.decode, view: n.view }
}
/// A file of one picture is held by a render as it was when it was first asked for; of anything else it is remembered what it was.
fn hold(held: &Option<Arc<pn_render::held::Held>>, key: Key, s: Arc<dyn VideoSource>, stamp: Option<Stamp>) -> Result<Arc<dyn VideoSource>> {
    let (Some(h), Some(stamp)) = (held, stamp) else { return Ok(s) };
    let one = s.frame_count() == 1 && key.2.view.long == 0 && pn_media::is_image(Path::new(&key.0));
    let same = h.saw(&key.0, key.2.decode.pictures, stamp);
    if !same && key.2.view.long > 0 {
        // a drawing that is drawn larger: the one that is held stands in for it
        return Err(MediaError::new(Fault::Unreadable, format!("{} was exchanged while it is being rendered", key.0)).into());
    }
    if one {
        h.keep_source(key, s.clone())
    }
    Ok(s)
}
#[cfg(test)]
impl FrameServer {
    /// A source that the test makes, open already.
    pub(crate) fn put(&self, path: &str, src: Arc<dyn VideoSource>) {
        let now = Instant::now() + Duration::from_secs(600);
        self.open.lock().insert((path.into(), 0, OpenOptions { downscale: 1, ..Default::default() }), Opened { src: Ok(src), at: now, used: now, looked: now, stamp: None });
    }
}
impl FrameServer {
    /// Called (from whatever thread asks for a frame) when a source is opened again because another file lies there now.
    pub fn on_replaced(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.replaced.lock() = Some(Arc::new(f))
    }
    /// The sources of these files are looked at with the next frame, not at their next turn.
    pub fn look_again(&self, paths: &std::collections::HashSet<&str>) {
        let long = Instant::now().checked_sub(LOOK);
        for (k, o) in self.open.lock().iter_mut().filter(|(k, _)| paths.contains(k.0.as_str())) {
            let _ = k;
            o.looked = long.unwrap_or(o.looked);
        }
    }
    /// All of them: the Mac has slept.
    pub(crate) fn look_again_at_all(&self) {
        let long = Instant::now().checked_sub(LOOK);
        self.open.lock().values_mut().for_each(|o| o.looked = long.unwrap_or(o.looked))
    }
    pub fn source(&self, path: &str, stream: u32) -> Result<Arc<dyn VideoSource>> {
        self.source_as(path, stream, OpenOptions { downscale: 1, ..Default::default() })
    }
    /// A file whose pictures come from somewhere else as long as this is set (a live input); None: the file again.
    pub fn set_live(&self, live: Option<(String, Arc<dyn VideoSource>)>) {
        let mut l = self.live.lock();
        *l = live;
        self.any_live.store(l.is_some(), std::sync::atomic::Ordering::Release)
    }
    pub fn source_as(&self, path: &str, stream: u32, o: OpenOptions) -> Result<Arc<dyn VideoSource>> {
        if self.any_live.load(std::sync::atomic::Ordering::Acquire)
            && let Some(s) = self.live.lock().as_ref().filter(|l| l.0 == path).map(|l| l.1.clone())
        {
            return Ok(s);
        }
        let key = (path.to_string(), stream, o);
        let held = pn_render::held::now();
        if let Some((s, _)) = held.as_ref().and_then(|h| h.still(&key)) {
            return Ok(s);
        }
        let now = Instant::now();
        {
            let mut g = self.open.lock();
            if let Some(x) = g.get_mut(&key) {
                x.used = now;
                match &x.src {
                    Ok(s) => {
                        // (what a render begins with is what lies there when it begins with it)
                        if now - x.looked < LOOK && held.as_ref().is_none_or(|h| h.was_seen(path, o.decode.pictures)) {
                            return Ok(s.clone());
                        }
                        x.looked = now;
                        let stamp = pn_media::stamp_as(Path::new(path), key.2.decode.pictures).ok();
                        // (what is gone is read on; something else in its place is not it)
                        if x.stamp == stamp || stamp.is_none() && !Path::new(path).exists() {
                            let (s, stamp) = (s.clone(), x.stamp);
                            drop(g);
                            return hold(&held, key, s, stamp);
                        }
                        // picture and sound change together
                        if let Some(f) = self.replaced.lock().clone() {
                            f()
                        }
                    }
                    Err((f, e)) if now - x.at < RETRY => return Err(MediaError::new(*f, e.clone()).into()),
                    Err(_) => {}
                }
            }
        }
        let stamp = pn_media::stamp_as(Path::new(path), o.decode.pictures).ok();
        let r = open_video(Path::new(path), stream, o);
        let src = match &r {
            Ok(s) => Ok(s.clone()),
            Err(e) => Err((MediaError::fault(e), format!("{e:#}"))),
        };
        {
            let mut g = self.open.lock();
            g.retain(|_, o| now.saturating_duration_since(o.used) < IDLE);
            g.insert(key.clone(), Opened { src, at: Instant::now(), used: now, looked: now, stamp });
        }
        r.and_then(|s| hold(&held, key, s, stamp))
    }
    fn index(&self, n: &Need) -> Result<(Arc<dyn VideoSource>, i64)> {
        let s = self.source_as(&n.path, n.stream, read_as(n))?;
        let i = (s.frame_at(n.t) + n.step as i64).clamp(0, (s.frame_count() - 1).max(0));
        // a file that was cut short since it was imported: its last picture is not what belongs behind it, nor in the gaps before it where
        // pictures are stored out of order
        let have = s.info().duration;
        if n.end > have + n.frame && n.t < n.end {
            let gap = n.step == 0 && n.t > have - Time::SECOND && n.t - s.frame_pts(i) >= n.frame - n.frame / 50;
            if n.t >= have || gap {
                let text = format!("{} ends at {} and had {} when it was imported", n.path, have.clock(), n.end.clock());
                return Err(MediaError::new(Fault::Unreadable, text).into());
            }
        }
        Ok((s, i))
    }
    /// Its picture is there, and nothing has to be opened for it.
    pub fn at_hand(&self, n: &Need) -> bool {
        let src = self.open.lock().get(&(n.path.clone(), n.stream, read_as(n))).and_then(|o| o.src.as_ref().ok().cloned());
        src.is_some_and(|s| s.try_get(s.frame_at(n.t)).is_some())
    }
    /// It does not stay in memory.
    pub fn forget(&self, n: &Need) {
        let src = self.open.lock().get(&(n.path.clone(), n.stream, read_as(n))).and_then(|o| o.src.as_ref().ok().cloned());
        src.into_iter().for_each(|s| s.forget(s.frame_at(n.t)))
    }
    /// The same photo as it is there already: at another size, or else developed for another light.
    pub fn other_way(&self, n: &Need) -> Option<Develop> {
        let own = read_as(n);
        let alike = |o: &OpenOptions| {
            let d = Decode { raw: own.decode.raw, ..o.decode };
            let (a, b) = (o.decode.raw, own.decode.raw);
            a.reduce < pn_media::STANDS_IN && OpenOptions { decode: d, ..*o } == own && (a.space, a.gamut) == (b.space, b.gamut)
        };
        let all: Vec<(Develop, Instant, Arc<dyn VideoSource>)> = {
            let g = self.open.lock();
            let same = g.iter().filter(|(k, _)| k.0 == n.path && k.1 == n.stream && alike(&k.2));
            same.filter_map(|(k, o)| Some((k.2.decode.raw, o.used, o.src.as_ref().ok()?.clone()))).collect()
        };
        let there = all.into_iter().filter(|(_, _, s)| s.try_get(s.frame_at(n.t)).is_some());
        // (the largest of those that are the same but for their size; else the one that was looked at last)
        let size_only = |d: &Develop| Develop { reduce: own.decode.raw.reduce, ..*d } == own.decode.raw;
        there.max_by_key(|(d, used, _)| (size_only(d), size_only(d).then_some(u8::MAX - d.reduce), *used)).map(|x| x.0)
    }
    /// Cache only.
    pub fn try_get(&self, n: &Need) -> Option<FrameRef> {
        let (s, i) = self.index(n).ok()?;
        s.try_get(i)
    }
    pub fn get(&self, n: &Need) -> Result<FrameRef> {
        let (s, i) = self.index(n)?;
        s.get(i)
    }
    /// For something that goes on for a while: a player, a render, an analysis.
    pub fn reader(self: &Arc<Self>, prio: Priority) -> Reader {
        // windows of readers must not meet those of anybody else on the same clip
        let id = 1 + self.readers.fetch_add(1, Relaxed);
        Reader { fs: self.clone(), prio, id, held: Mutex::default(), soon: Mutex::default(), told: Mutex::default() }
    }
    /// Decode everything a plan needs, in parallel, blocking, for a person who waits.
    pub fn collect(&self, plan: &Plan) -> FrameSet {
        self.collect_as(plan, PERSON, &mut |_, _| {}, &|_| true)
    }
    fn collect_as(
        &self,
        plan: &Plan,
        who: Who,
        seen: &mut dyn FnMut(Key, &Arc<dyn VideoSource>),
        only: &dyn Fn(&Need) -> bool,
    ) -> FrameSet {
        let mut out = FrameSet::default();
        let (mut list, mut needs): (Vec<(Arc<dyn VideoSource>, i64)>, Vec<&Need>) = (vec![], vec![]);
        let fault = |n: &Need, frame: i64, e: &AnyError| FrameFault {
            media: n.media,
            clip: n.clip,
            path: n.path.clone(),
            pictures: n.decode.pictures,
            frame,
            fault: MediaError::fault(e),
            text: format!("{e:#}"),
            shown: false,
        };
        let wishes: Vec<&Need> = plan.all_wishes().into_iter().filter(|n| only(n)).collect();
        if plan.hurried() {
            // drawn meanwhile; until then what is larger stands in
            for n in &wishes {
                if let Some(f) = self.part(n) {
                    out.frames.insert((n.path.clone(), n.stream, read_as(n), 0), f);
                }
            }
        }
        for n in plan.all_needs().into_iter().filter(|n| only(n)).chain(wishes.into_iter().filter(|_| !plan.hurried())) {
            match self.index(n) {
                Ok((s, i)) => {
                    seen((n.path.clone(), n.stream, read_as(n)), &s);
                    if !needs.iter().zip(&list).any(|(m, l)| l.1 == i && m.stream == n.stream && read_as(m) == read_as(n) && m.path == n.path) {
                        list.push((s, i));
                        needs.push(n)
                    }
                }
                // (the picture that stands in for it has its own)
                Err(e) if n.view.long > 0 => logw!("engine", "{}: {e:#}", n.path),
                Err(e) => out.faults.push(fault(n, -1, &e)),
            }
        }
        // (of a render that holds no still nothing is asked)
        let held = pn_render::held::now().filter(|h| h.holds_stills());
        let had = held.as_ref().map_or(vec![], |h| needs.iter().map(|n| h.still(&(n.path.clone(), n.stream, read_as(n))).and_then(|s| s.1)).collect());
        if had.iter().any(Option::is_some) {
            // (what is held is not asked for again)
            let mut k = had.into_iter();
            let mut rest = (vec![], vec![]);
            for (n, (s, i)) in needs.into_iter().zip(list) {
                match k.next().flatten() {
                    Some(f) => drop(out.frames.insert((n.path.clone(), n.stream, read_as(n), i), f)),
                    None => {
                        rest.0.push((s, i));
                        rest.1.push(n)
                    }
                }
            }
            (list, needs) = rest
        }
        // the list keeps every source open until its frames are there
        let ask = Ask { prio: who.prio, limit: who.limit, stop: who.stop };
        for ((r, n), (s, i)) in need(&list, &ask).into_iter().zip(&needs).zip(&list) {
            if let Some(h) = &held {
                let key = (n.path.clone(), n.stream, read_as(n));
                match &r {
                    Ok(f) => h.keep_frame(&key, f),
                    Err(_) => h.forget(&key),
                }
            }
            match r {
                Ok(f) => {
                    if f.concealed {
                        let text = s.instead(*i).unwrap_or_else(|| format!("frame {i} of {} is damaged; another picture stands in for it", n.path));
                        out.faults.push(FrameFault { text, shown: true, ..fault(n, *i, &MediaError::new(Fault::Damaged, "").into()) })
                    }
                    out.frames.insert((n.path.clone(), n.stream, read_as(n), *i), f);
                }
                // (the picture that stands in for it has its own)
                Err(e) if n.view.long > 0 => logw!("engine", "{}: {e:#}", n.path),
                Err(e) => out.faults.push(fault(n, *i, &e)),
            }
        }
        self.learn(&list, &needs, &out.faults);
        self.tell(&out.faults);
        self.tell_machine(&out, &needs);
        out
    }
    /// A part of a vector graphic, if it is there; else it is drawn beside what is going on.
    fn part(&self, n: &Need) -> Option<FrameRef> {
        let (key, now) = ((n.path.clone(), n.stream, read_as(n)), Instant::now());
        let mut g = self.parts.lock();
        g.retain(|k, d| d.busy || *k == key || now - d.used < KEEP);
        if let Some(d) = g.get_mut(&key) {
            d.used = now;
            return d.f.as_ref().map(|f| f.1.clone());
        }
        g.insert(key.clone(), Drawn { f: None, busy: true, used: now });
        drop(g);
        let parts = self.parts.clone();
        let _ = sys::spawn("pn.vector", sys::Qos::UserInitiated, move || {
            let f = open_video(Path::new(&key.0), key.1, key.2).and_then(|s| s.get(0).map(|f| (s, f)));
            if let Err(e) = &f {
                logw!("engine", "{}: {e:#}", key.0)
            }
            if let Some(d) = parts.lock().get_mut(&key) {
                (d.f, d.busy, d.used) = (f.ok(), false, Instant::now())
            }
        });
        None
    }
    /// Media that a picture is made without, or with another picture of them: also those that count as gone, for which it has a red field.
    pub fn lacking(&self, plan: &Plan, set: &FrameSet) -> Vec<FrameFault> {
        let mut out = set.faults.clone();
        plan.visit(&mut |p, l| {
            if !matches!(l.content, pn_render::Content::Offline) || out.iter().any(|f| f.clip == l.clip.id) {
                return;
            }
            let m = p.project.media.get(&l.clip.media);
            let path = m.map(|m| m.path.clone()).unwrap_or_default();
            let e = match m {
                None => MediaError::new(Fault::Missing, format!("the project has no media:{}", l.clip.media)),
                Some(m) if !m.info.has_video() => MediaError::new(Fault::Missing, format!("'{}' has no picture", m.name)),
                Some(m) => pn_media::reach_as(Path::new(&m.path), m.pictures()).err().unwrap_or_else(|| MediaError::new(Fault::Missing, format!("'{}' is offline in this project; relink it", m.name))),
            };
            out.push(FrameFault { media: l.clip.media, clip: l.clip.id, path, pictures: m.map_or(Pictures::Auto, |m| m.pictures()), frame: -1, fault: e.fault, text: e.text, shown: false })
        });
        out
    }
    /// Keeps what the sources found out, for the timeline.
    fn learn(&self, list: &[(Arc<dyn VideoSource>, i64)], needs: &[&Need], faults: &[FrameFault]) {
        for (k, n) in needs.iter().enumerate() {
            // a file used twice is looked at once
            if needs[..k].iter().any(|m| m.path == n.path && m.stream == n.stream && m.decode.pictures == n.decode.pictures) {
                continue;
            }
            let key = (n.path.clone(), n.decode.pictures, n.stream);
            let own = |f: &&FrameFault| f.path == n.path && f.pictures == n.decode.pictures;
            let bad = faults.iter().filter(own).find(|f| !f.shown && f.fault.of_file());
            let concealed = faults.iter().filter(own).any(|f| f.shown);
            let mut g = self.health.lock();
            let old = g.get(&key).cloned();
            if bad.is_none() && !concealed && old.is_none() {
                continue;
            }
            let stamp = pn_media::stamp_as(Path::new(&n.path), n.decode.pictures).ok();
            let mut new = old.as_ref().filter(|o| o.0 == stamp).map_or_else(Known::default, |o| o.1.clone());
            match bad {
                Some(f) => new.unreadable = Some(f.text.clone()),
                // another file of the same name, or a frame that could be had
                None if !faults.iter().filter(own).any(|f| !f.shown) => new.unreadable = None,
                None => {}
            }
            if concealed {
                let s = &list[k].0;
                let at = |i: i64| {
                    if i < s.frame_count() { s.frame_pts(i) } else { s.frame_pts(s.frame_count() - 1) + s.info().rate.frame_dur() }
                };
                let found = s.damage().into_iter().filter(|d| d.fault == Fault::Damaged).map(|d| (at(d.from), at(d.to)));
                new.damage.extend(found);
                new.damage.sort_unstable();
                new.damage.dedup();
            }
            if old.is_none_or(|o| o.1 != new || o.0 != stamp) {
                g.insert(key, (stamp, new));
                self.health_rev.fetch_add(1, Relaxed);
            }
        }
        // what could not even be opened
        for f in faults.iter().filter(|f| f.frame < 0 && f.fault.of_file()) {
            let mut g = self.health.lock();
            let k = g.entry((f.path.clone(), f.pictures, 0)).or_default();
            if k.1.unreadable.as_ref() != Some(&f.text) {
                k.1.unreadable = Some(f.text.clone());
                self.health_rev.fetch_add(1, Relaxed);
            }
        }
    }
    /// What was found out about a file while its frames were used.
    pub fn known(&self, path: &str, how: Pictures, stream: u32) -> Option<Known> {
        let g = self.health.lock();
        // (nearly always nothing is wrong with any)
        if g.is_empty() {
            return None;
        }
        g.get(&(path.to_string(), how, stream)).map(|k| k.1.clone()).filter(|k| *k != Known::default())
    }
    pub fn health_rev(&self) -> u64 {
        self.health_rev.load(Relaxed)
    }
    pub(crate) fn set_health(&self, h: &Arc<crate::health::Health>) {
        let _ = self.machine.set(h.clone());
    }
    /// Decoders that refuse and volumes that are not there are no fault of a file; the first picture of it says that it is over.
    fn tell_machine(&self, out: &FrameSet, needs: &[&Need]) {
        use crate::health::Fault as Machine;
        let Some(h) = self.machine.get().filter(|h| !out.faults.is_empty() || h.count() > 0) else { return };
        for f in &out.faults {
            match f.fault {
                Fault::NotMounted => h.away(&f.path),
                Fault::Unavailable => _ = h.tell(Machine::Decoder, file_name(&f.path), &f.text),
                _ => {}
            }
        }
        for n in needs.iter().filter(|n| !out.faults.iter().any(|f| f.path == n.path)) {
            h.over(Machine::Decoder, Some(file_name(&n.path)))
        }
    }
    /// Logs each kind of trouble of a file every few seconds, not for every frame.
    fn tell(&self, faults: &[FrameFault]) {
        for f in faults.iter().filter(|f| f.fault != Fault::Cancelled) {
            let mut g = self.told.lock();
            let k = (f.path.clone(), f.fault);
            if g.get(&k).is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
                if g.len() > 512 {
                    g.clear()
                }
                g.insert(k, Instant::now());
                logw!("frames", "{}", f.text)
            }
        }
    }
    /// Announce upcoming use so decoders run ahead.
    pub fn hint(&self, plan: &Plan, dir: i32, ahead: u32, rate: FrameRate) {
        self.hint_as(plan, PERSON, dir, ahead, rate, &|_| true)
    }
    fn hint_as(&self, plan: &Plan, who: Who, dir: i32, ahead: u32, rate: FrameRate, only: &dyn Fn(&Need) -> bool) {
        for w in self.windows(plan, who.id, rate, only) {
            w.tell(who.prio, dir, ahead)
        }
    }
    /// Where the clips of a plan are in their sources.
    fn windows(&self, plan: &Plan, id: u64, rate: FrameRate, only: &dyn Fn(&Need) -> bool) -> Vec<Ahead> {
        let needs = plan.all_needs().into_iter().filter(|n| !n.still && only(n));
        needs
            .filter_map(|n| {
                let (src, next) = self.index(n).ok()?;
                let src_fps = src.info().rate.fps().max(1.0);
                let step = ((n.speed.abs() * src_fps / rate.fps()).round() as u32).max(1);
                Some(Ahead { clip: n.clip, path: n.path.clone(), src, stream: n.clip ^ id.rotate_left(40), next, back: n.speed < 0.0, step })
            })
            .collect()
    }
    /// Forget all sources. What a reader works with stays open until it is done with it.
    pub fn close_all(&self) {
        self.open.lock().clear()
    }
    pub fn close(&self, path: &str) {
        self.open.lock().retain(|k, _| k.0 != path)
    }
    pub fn set_hold(&self, h: Hold) {
        *self.hold.lock() = Arc::new(h)
    }
    /// The application went into the background or came back: meanwhile nothing is held for a playhead.
    pub fn set_away(&self, away: bool) {
        let mut r = self.rests.lock();
        r.away = away;
        if away {
            r.rev += 1;
            r.by.drain().flat_map(|x| x.1).for_each(|w| w.stop())
        }
    }
    pub fn away(&self) -> bool {
        self.rests.lock().away
    }
    /// How often something had to be let go of.
    pub fn released(&self) -> u64 {
        self.rests.lock().rev
    }
    /// `release`, until nothing is being read any more, but at most this long.
    pub fn release_within(&self, under: &Path, most: Duration) -> Vec<std::path::PathBuf> {
        let t = Instant::now();
        loop {
            let left = self.release(under);
            if left.is_empty() || t.elapsed() > most {
                return left;
            }
            std::thread::sleep(Duration::from_millis(10))
        }
    }
    /// Let go of everything under a path, so that its volume can be ejected; returns the files that are still being read.
    pub fn release(&self, under: &Path) -> Vec<std::path::PathBuf> {
        {
            // from here on no resting playhead asks for them again
            let mut r = self.rests.lock();
            r.rev += 1;
            for v in r.by.values_mut() {
                v.retain(|w| {
                    let away = Path::new(&w.path).starts_with(under);
                    if away {
                        w.stop()
                    }
                    !away
                })
            }
        }
        self.open.lock().retain(|k, _| !Path::new(&k.0).starts_with(under));
        release(under)
    }
    pub fn lookup<'a>(&'a self, set: &'a FrameSet) -> impl Frames + 'a {
        move |n: &Need| -> Option<FrameRef> {
            if n.view.long > 0 {
                return set.frames.get(&(n.path.clone(), n.stream, read_as(n), 0)).cloned();
            }
            let (s, i) = self.index(n).ok()?;
            set.frames.get(&(n.path.clone(), n.stream, read_as(n), i)).cloned().or_else(|| s.try_get(i))
        }
    }
}

/// Frames that a clip will need, as its source is told.
struct Ahead {
    clip: Id,
    path: String,
    src: Arc<dyn VideoSource>,
    stream: u64,
    next: i64,
    back: bool,
    step: u32,
}
impl Ahead {
    fn tell(&self, prio: Priority, dir: i32, ahead: u32) {
        self.src.hint_as(prio, self.stream, self.next, if self.back { -dir } else { dir }, ahead * self.step.min(4), self.step)
    }
    /// For a render: what it has passed does not stay in memory.
    fn tell_once(&self, dir: i32, ahead: u32) {
        self.src.hint_once(self.stream, self.next, if self.back { -dir } else { dir }, ahead * self.step.min(4), self.step)
    }
    fn stop(&self) {
        self.src.hint_as(Priority::Background, self.stream, self.next, 0, 0, 1)
    }
    /// Memory of the source's frames for one frame of the timeline.
    fn bytes(&self) -> u64 {
        let i = self.src.info();
        let px = (i.coded_w.max(i.width) as u64 * i.coded_h.max(i.height) as u64).max(1);
        let half_samples = match i.chroma {
            420 => 3,
            422 => 4,
            _ => 8,
        };
        px * half_samples / 2 * if i.bit_depth > 8 { 2 } else { 1 } * self.step.min(4) as u64
    }
}
/// Frames ahead of a playhead that rests: they may take a quarter of the cache, what was looked at before stays.
fn room(budget: u64, per_frame: u64, want: u32) -> u32 {
    (budget / 4 / per_frame.max(1)).clamp(1, want.max(1) as u64) as u32
}
/// An announced window is forgotten by its source after a while.
const AGAIN: Duration = Duration::from_secs(1);
/// Marks the windows of a user at a second place of the same clips.
const ELSEWHERE: u64 = 1 << 23;
fn clips(p: &Plan) -> HashSet<Id> {
    p.all_needs().into_iter().map(|n| n.clip).collect()
}
/// The first plan before `span` that uses a clip.
fn first_with(c: Id, span: i64, at: &dyn Fn(i64) -> Option<Plan>) -> Option<Plan> {
    let (mut lo, mut hi, mut first) = (0, span, None);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        match at(mid).filter(|p| clips(p).contains(&c)) {
            Some(p) => (hi, first) = (mid, Some(p)),
            None => lo = mid,
        }
    }
    first
}

/// One user of frames. Dropping it lets go of its sources.
pub struct Reader {
    fs: Arc<FrameServer>,
    prio: Priority,
    id: u64,
    held: Mutex<HashMap<Key, (Arc<dyn VideoSource>, Instant)>>,
    /// Clips that were announced and are not in use yet.
    soon: Mutex<HashMap<Id, Instant>>,
    /// Windows that were announced, by stream. They hold no file open.
    told: Mutex<HashMap<u64, std::sync::Weak<dyn VideoSource>>>,
}
impl Drop for Reader {
    fn drop(&mut self) {
        if self.prio == Priority::Background {
            self.quiet()
        }
        self.let_go()
    }
}
impl Reader {
    /// A person waits 20 s at most, background work two minutes (a decoder that does not answer is found out much earlier).
    fn who<'a>(&self, stop: Option<&'a dyn Fn() -> bool>) -> Who<'a> {
        let limit = if self.prio == Priority::Interactive { PERSON.limit } else { Duration::from_secs(120) };
        Who { prio: self.prio, id: self.id, limit, stop }
    }
    pub fn collect(&self, plan: &Plan) -> FrameSet {
        self.collect_until(plan, None)
    }
    /// `stop` ends the wait; what is missing then has the fault `Cancelled`.
    pub fn collect_until(&self, plan: &Plan, stop: Option<&dyn Fn() -> bool>) -> FrameSet {
        self.collect_of(plan, stop, &|_| true)
    }
    /// Some of the needs of a plan.
    pub fn collect_of(&self, plan: &Plan, stop: Option<&dyn Fn() -> bool>, only: &dyn Fn(&Need) -> bool) -> FrameSet {
        let now = Instant::now();
        let mut held = self.held.lock();
        held.retain(|_, h| now - h.1 < KEEP);
        let mut using = vec![];
        let set = {
            let mut seen = |k: Key, s: &Arc<dyn VideoSource>| {
                using.push((k, s.clone()));
            };
            // not while the frames are decoded: others may ask meanwhile
            parking_lot::MutexGuard::unlocked(&mut held, || self.fs.collect_as(plan, self.who(stop), &mut seen, only))
        };
        let now = Instant::now();
        held.extend(using.into_iter().map(|(k, s)| (k, (s, now))));
        set
    }
    /// Stills that a plan shows are held from here on, for a render that may take its picture from somewhere else: what it is called by is what they are.
    pub fn hold(&self, plan: &Plan) {
        let Some(h) = pn_render::held::now() else { return };
        let new = |n: &Need| n.still && h.still(&(n.path.clone(), n.stream, read_as(n))).is_none_or(|s| s.1.is_none());
        if plan.all_needs().into_iter().any(new) {
            self.collect_of(plan, None, &new);
        }
    }
    pub fn hint(&self, plan: &Plan, dir: i32, ahead: u32, rate: FrameRate) {
        self.hint_of(plan, dir, ahead, rate, &|_| true);
        if self.prio == Priority::Background {
            self.passed(plan)
        }
    }
    /// Clips that a render has passed: what was made ahead of their ends is not needed, nor the room that is kept for it.
    fn passed(&self, now: &Plan) {
        let on: HashSet<u64> = clips(now).iter().chain(self.soon.lock().keys()).map(|c| c ^ self.id.rotate_left(40)).collect();
        self.told.lock().retain(|stream, src| {
            let stays = on.contains(stream);
            if !stays && let Some(s) = src.upgrade() {
                s.hint_as(Priority::Background, *stream, 0, 0, 0, 1)
            }
            stays
        })
    }
    /// Announce the clips that `later`, `span` frames on, uses and `now` does not, each from its first picture; `at` gives the plans between.
    /// A clip in use runs ahead by itself: a window that jumps away from it and back makes the decoder of a long GOP start over at the key frame.
    pub fn hint_next(&self, now: &Plan, later: &Plan, span: i64, at: &dyn Fn(i64) -> Option<Plan>, dir: i32, ahead: u32, rate: FrameRate) {
        self.hint_next_if(now, later, span, at, dir, ahead, rate, &|_| true)
    }
    /// The same, but for clips whose first picture need not be drawn.
    #[allow(clippy::too_many_arguments)]
    pub fn hint_next_if(
        &self,
        now: &Plan,
        later: &Plan,
        span: i64,
        at: &dyn Fn(i64) -> Option<Plan>,
        dir: i32,
        ahead: u32,
        rate: FrameRate,
        drawn: &dyn Fn(&Plan) -> bool,
    ) {
        let (used, next, t) = (clips(now), clips(later), Instant::now());
        let mut soon = self.soon.lock();
        soon.retain(|c, told| next.contains(c) && !used.contains(c) && t - *told < AGAIN);
        for c in next.difference(&used) {
            if soon.contains_key(c) {
                continue;
            }
            let first = first_with(*c, span, at);
            let first = first.as_ref().unwrap_or(later);
            if !drawn(first) {
                continue;
            }
            soon.insert(*c, t);
            self.hint_of(first, dir, ahead, rate, &|n| n.clip == *c)
        }
    }
    /// The playhead rests. `at(k)` is what playing on needs `k` frames from here: the first `ahead` frames are made behind everything that
    /// somebody waits for, also those of a clip that begins among them. Asked again it keeps them, and the decoders where they stopped.
    /// `rev`: what `resting` said when it was put down. None: it is over, something had to be let go of; else how many clips are held.
    pub fn rest(&self, rev: u64, hold: &Hold, at: &dyn Fn(i64) -> Option<Plan>, dir: i32, ahead: u32, rate: FrameRate) -> Option<usize> {
        let next = at(1)?;
        // what was let go of is not even opened again
        if self.fs.released() != rev {
            return None;
        }
        let may = |n: &Need| hold.may(Path::new(&n.path));
        let mut v = self.fs.windows(&next, self.id, rate, &may);
        if let Some(later) = at(ahead as i64) {
            for c in clips(&later).difference(&clips(&next)) {
                let first = first_with(*c, ahead as i64, at);
                v.extend(self.fs.windows(first.as_ref().unwrap_or(&later), self.id, rate, &|n| n.clip == *c && may(n)));
            }
        }
        let ahead = room(pn_media::cache::stats().budget, v.iter().map(Ahead::bytes).sum(), ahead.saturating_sub(1));
        // whoever lets go of something waits for this and finds all of it
        let mut r = self.fs.rests.lock();
        if r.rev != rev {
            return None;
        }
        for w in &v {
            w.tell(Priority::Background, dir, ahead)
        }
        let n = v.len();
        r.by.insert(self.id, v);
        Some(n)
    }
    /// How long files are held, and the state that `rest` goes on from; None: nothing is held now.
    pub fn resting(&self) -> Option<(Arc<Hold>, u64)> {
        let h = self.fs.hold.lock().clone();
        let r = self.fs.rests.lock();
        (!r.away && !(h.strained)()).then(|| (h, r.rev))
    }
    /// The playhead does not rest there any more: what nobody has made yet is not wanted, except for the clips that play on `now`.
    pub fn leave(&self, now: Option<&Plan>) {
        let Some(v) = self.fs.rests.lock().by.remove(&self.id) else { return };
        let on = now.map(clips).unwrap_or_default();
        v.iter().filter(|w| !on.contains(&w.clip)).for_each(Ahead::stop)
    }
    /// It rests for long: nothing is held for it any more. What was made stays in the cache as long as there is room.
    pub fn let_go(&self) {
        self.leave(None)
    }
    /// Announce the use of clips that play `now` at another place: windows of their own, next to those of `hint`.
    pub fn hint_again(&self, now: &Plan, plan: &Plan, dir: i32, ahead: u32, rate: FrameRate) {
        let (used, who) = (clips(now), self.who(None));
        self.tell(plan, Who { id: who.id ^ ELSEWHERE, ..who }, dir, ahead, rate, &|n| used.contains(&n.clip))
    }
    pub fn hint_of(&self, plan: &Plan, dir: i32, ahead: u32, rate: FrameRate, only: &dyn Fn(&Need) -> bool) {
        self.tell(plan, self.who(None), dir, ahead, rate, only)
    }
    fn tell(&self, plan: &Plan, who: Who, dir: i32, ahead: u32, rate: FrameRate, only: &dyn Fn(&Need) -> bool) {
        let v = self.fs.windows(plan, who.id, rate, only);
        let mut told = self.told.lock();
        if told.len() > 256 {
            told.retain(|_, s| s.strong_count() > 0)
        }
        for w in v {
            if who.prio == Priority::Background { w.tell_once(dir, ahead) } else { w.tell(who.prio, dir, ahead) }
            told.insert(w.stream, Arc::downgrade(&w.src));
        }
    }
    /// Nothing of what was announced is wanted any more: it is taken back, with the room that it keeps among decoded frames.
    pub fn quiet(&self) {
        for (stream, src) in self.told.lock().drain() {
            if let Some(s) = src.upgrade() {
                s.hint_as(Priority::Background, stream, 0, 0, 0, 1)
            }
        }
        self.soon.lock().clear()
    }
    pub fn lookup<'a>(&'a self, set: &'a FrameSet) -> impl Frames + 'a {
        self.fs.lookup(set)
    }
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::playback::{Playback, ViewSettings};
    use pn_model::*;

    const R: FrameRate = FrameRate::new(60, 1);
    /// A source that writes down which windows are announced and has no pictures.
    pub(crate) struct Spy {
        info: VideoStream,
        told: Mutex<Vec<(u64, i64)>>,
        /// Everything that was announced, in order: (how urgently, stream, next, direction, how many).
        pub(crate) all: Mutex<Vec<(Priority, u64, i64, i32, u32)>>,
    }
    impl VideoSource for Spy {
        fn info(&self) -> &VideoStream {
            &self.info
        }
        fn frame_count(&self) -> i64 {
            self.info.frames
        }
        fn frame_at(&self, t: Time) -> i64 {
            R.to_frame(t).clamp(0, self.info.frames - 1)
        }
        fn frame_pts(&self, i: i64) -> Time {
            R.from_frame(i)
        }
        fn try_get(&self, _: i64) -> Option<FrameRef> {
            None
        }
        fn get(&self, _: i64) -> Result<FrameRef> {
            bail!("no pictures")
        }
        fn request(&self, _: i64, _: Priority, done: Box<dyn FnOnce(Result<FrameRef>) + Send>) {
            done(Err(anyhow!("no pictures")))
        }
        fn hint(&self, stream: u64, next: i64, _: i32, _: u32, _: u32) {
            self.told.lock().push((stream, next))
        }
        fn hint_as(&self, prio: Priority, stream: u64, next: i64, dir: i32, ahead: u32, step: u32) {
            self.all.lock().push((prio, stream, next, dir, ahead));
            if prio == Priority::Interactive {
                self.hint(stream, next, dir, ahead, step)
            }
        }
        fn is_hardware(&self) -> bool {
            false
        }
    }
    fn put(fs: &FrameServer, spy: &Arc<Spy>) {
        let now = Instant::now() + Duration::from_secs(600);
        fs.open.lock().insert(("/spy".into(), 0, OpenOptions { downscale: 1, ..Default::default() }), Opened { src: Ok(spy.clone()), at: now, used: now, looked: now, stamp: None });
    }
    /// One source, played as consecutive clips of so many frames.
    pub(crate) fn rig(clips: &[i64]) -> (Arc<Spy>, Arc<FrameServer>, Arc<Project>) {
        let frames: i64 = clips.iter().sum();
        let info = VideoStream {
            width: 64,
            height: 36,
            coded_w: 64,
            coded_h: 36,
            par: 1.0,
            rate: R,
            frames,
            duration: R.from_frame(frames),
            bit_depth: 8,
            ..Default::default()
        };
        let spy = Arc::new(Spy { info: info.clone(), told: Default::default(), all: Default::default() });
        let fs = Arc::new(FrameServer::default());
        fs.set_hold(Hold { volume: Box::new(|_| VolumeKind::Internal), ..Hold::default() });
        put(&fs, &spy);
        let mut p = Project::default();
        let media = p.new_id();
        let mut m = MediaItem { id: media, path: "/spy".into(), ..Default::default() };
        m.info.video = vec![info];
        m.info.duration = R.from_frame(frames);
        p.media.insert(media, Arc::new(m));
        let mut at = 0;
        let mut t = Track { id: p.new_id(), ..Default::default() };
        for n in clips {
            t.clips.push(Arc::new(Clip {
                id: p.new_id(),
                media,
                start: R.from_frame(at),
                src_in: R.from_frame(at),
                dur: R.from_frame(*n),
                ..Default::default()
            }));
            at += n;
        }
        p.add_sequence(Sequence { rate: R, width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
        (spy, fs, Arc::new(p))
    }
    /// What was announced while it played, as (stream, frame).
    fn played(spy: &Spy, fs: Arc<FrameServer>, p: &Project, marks: Option<(i64, i64)>, secs: f64) -> Vec<(u64, i64)> {
        let mut p = p.clone();
        let id = *p.sequences.keys().next().unwrap();
        let s = p.seq_mut(id).unwrap();
        (s.mark_in, s.mark_out) = (marks.map(|m| R.from_frame(m.0)), marks.map(|m| R.from_frame(m.1)));
        let pb = Playback::new(Arc::new(Document::new(p)), fs);
        pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
        pb.set_loop(marks.is_some());
        pb.play(1.0);
        let t = Instant::now();
        while pb.is_playing() && t.elapsed().as_secs_f64() < secs {
            // what is due is taken, as a viewer does
            pb.current();
            std::thread::sleep(Duration::from_millis(5))
        }
        // the parked picture at the end is not part of it
        let told = spy.told.lock().clone();
        pb.shutdown();
        told
    }
    /// A window that jumps ahead of the playhead and back makes the decoder of a long GOP start over at the key frame, every time.
    #[test]
    fn the_window_of_a_playing_clip_never_jumps() {
        let (spy, fs, p) = rig(&[90, 30]);
        let told = played(&spy, fs, &p, None, 30.0);
        let (mut last, mut streams) = (HashMap::new(), vec![]);
        for (s, next) in &told {
            if !streams.contains(s) {
                streams.push(*s)
            }
            let was = last.insert(*s, *next).unwrap_or(*next);
            assert!(*next >= was, "the window went from {was} back to {next}");
        }
        assert_eq!(streams.len(), 2, "both clips are announced, each as its own stream");
        let second = told.iter().position(|x| x.0 == streams[1]).unwrap();
        assert_eq!(told[second].1, 90, "the second clip is announced from its first picture");
        let playing = told[..second].iter().map(|x| x.1).max().unwrap();
        assert!((55..90).contains(&playing), "it is announced about half a second early, not at frame {playing}");
    }
    #[test]
    fn the_start_of_a_loop_is_prepared_beside_what_plays() {
        let (spy, fs, p) = rig(&[90]);
        let told = played(&spy, fs, &p, Some((20, 60)), 2.0);
        let main = told[0].0;
        let mut back = vec![];
        for w in told.iter().filter(|x| x.0 == main).collect::<Vec<_>>().windows(2) {
            if w[1].1 < w[0].1 {
                back.push((w[0].1, w[1].1))
            }
        }
        assert!(!back.is_empty() && back.iter().all(|b| b.0 >= 55 && b.1 <= 25), "only at the end of a lap: {back:?}");
        assert!(told.iter().any(|x| x.0 != main && x.1 == 20), "the first picture of the lap is announced on its own");
    }
    /// A playhead that can be put down: player and source.
    fn parked(clips: &[i64]) -> (Arc<Spy>, Arc<Playback>) {
        let (spy, fs, p) = rig(clips);
        let pb = Playback::new(Arc::new(Document::new((*p).clone())), fs);
        pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
        (spy, pb)
    }
    type Told = (Priority, u64, i64, i32, u32);
    /// What is announced within `ms` from now on.
    fn told(spy: &Spy, ms: u64, until: impl Fn(&[Told]) -> bool) -> Vec<Told> {
        let t = Instant::now();
        while t.elapsed().as_millis() < ms as u128 && !until(&spy.all.lock()) {
            std::thread::sleep(Duration::from_millis(2))
        }
        spy.all.lock().clone()
    }
    const NOT_YET: fn(&[Told]) -> bool = |_| false;
    const SOME: fn(&[Told]) -> bool = |v| !v.is_empty();
    #[test]
    fn a_resting_playhead_has_the_next_pictures_made() {
        let (spy, pb) = parked(&[90]);
        pb.seek(R.from_frame(20), false);
        // within the first tenth of a second it may still be on its way (a test that is held up for longer sees nothing of this)
        let t = Instant::now();
        let v = told(&spy, 100, NOT_YET);
        assert!(v.is_empty() || t.elapsed() > Duration::from_millis(140), "nothing while it may still move: {v:?}");
        let v = told(&spy, 10_000, SOME);
        let (main, t) = (v[0].1, Instant::now());
        assert_eq!(v[0], (Priority::Background, main, 21, 1, 11), "frames 21 to 32, behind everything else");
        // it stays: the same window is kept, and is not told all the time
        let v = told(&spy, 3000, |v| v.len() >= 3);
        assert!(v.iter().all(|x| *x == v[0]), "{v:?}");
        assert!(v.len() <= 4, "{} times in {:?}", v.len(), t.elapsed());
        // it moves: what is not made is not wanted, and nothing is announced before it rests again
        spy.all.lock().clear();
        pb.seek(R.from_frame(40), false);
        let v = told(&spy, 10_000, SOME);
        assert_eq!(v[0], (Priority::Background, main, 21, 0, 0), "dropped at once");
        let v = told(&spy, 10_000, |v| v.len() > 1);
        assert_eq!(v[1], (Priority::Background, main, 41, 1, 11));
        // play goes on with that window: not dropped, never behind what is shown
        spy.all.lock().clear();
        pb.play(1.0);
        let v = told(&spy, 10_000, |v| v.len() > 3);
        assert!(v.iter().all(|x| x.0 == Priority::Interactive && x.1 == main && x.3 == 1), "{v:?}");
        assert!(v[0].2 >= 41 && v.windows(2).all(|w| w[1].2 >= w[0].2), "{v:?}");
        pb.shutdown();
    }
    #[test]
    fn nothing_is_made_ahead_while_the_playhead_is_dragged_or_skimmed() {
        let (spy, pb) = parked(&[90]);
        let t = Instant::now();
        let (mut f, mut held_up, mut last) = (0, 0, t);
        while t.elapsed() < Duration::from_millis(900) {
            f = (f + 1) % 80;
            pb.seek(R.from_frame(f), true);
            std::thread::sleep(Duration::from_millis(20));
            // a pause of the test itself is a rest
            held_up += (last.elapsed() > Duration::from_millis(120)) as usize;
            last = Instant::now()
        }
        let dragged = spy.all.lock().clone();
        assert!(dragged.iter().filter(|x| x.3 != 0).count() <= held_up, "{held_up}: {dragged:?}");
        told(&spy, 10_000, |v| v.iter().any(|x| x.3 != 0 && x.2 == f + 1));
        // skimming shows other frames; the playhead has not moved, but nobody is about to play
        pb.peek(Some(R.from_frame(60)));
        told(&spy, 10_000, |v| v.last().is_some_and(|x| x.3 == 0));
        spy.all.lock().clear();
        assert_eq!(told(&spy, 500, NOT_YET), []);
        pb.peek(None);
        let v = told(&spy, 10_000, SOME);
        assert_eq!((v[0].2, v[0].3), (f + 1, 1));
        pb.shutdown();
    }
    #[test]
    fn it_follows_the_direction_that_was_played_and_the_cuts() {
        let (spy, pb) = parked(&[60, 60]);
        // across a cut the next clip too, from its first picture
        pb.seek(R.from_frame(54), false);
        let v = told(&spy, 10_000, |v| v.len() >= 2);
        assert_eq!((v[0].2, v[0].3, v[1].2, v[1].3), (55, 1, 60, 1));
        assert_ne!(v[0].1, v[1].1, "each clip as its own stream");
        // backwards, after it was played backwards
        pb.seek(R.from_frame(50), false);
        pb.play(-1.0);
        std::thread::sleep(Duration::from_millis(30));
        pb.pause();
        spy.all.lock().clear();
        pb.seek(R.from_frame(30), false);
        let v = told(&spy, 10_000, |v| v.iter().any(|x| x.2 == 29));
        assert!(v.iter().any(|x| (x.0, x.2, x.3, x.4) == (Priority::Background, 29, -1, 11)), "{v:?}");
        // at the end there is nothing more
        pb.play(1.0);
        pb.pause();
        pb.seek(R.from_frame(119), false);
        told(&spy, 1000, NOT_YET);
        spy.all.lock().clear();
        assert_eq!(told(&spy, 400, NOT_YET), []);
        pb.shutdown();
    }
    #[test]
    fn pictures_ahead_of_a_resting_playhead_take_a_part_of_the_memory() {
        let gb = 1u64 << 30;
        // 4K 10 bit 4:2:0 and 8K on a Mac with 16 GB
        let (uhd, uhd8) = (3840 * 2160 * 3, 7680 * 4320 * 3);
        assert_eq!((room(4 * gb, uhd, 11), room(4 * gb, uhd8, 11)), (11, 10));
        // four layers of 8K: fewer, but one at least
        assert_eq!((room(4 * gb, 4 * uhd8, 11), room(gb, 8 * uhd8, 11), room(0, 0, 11)), (2, 1, 1));
        let (spy, ..) = rig(&[10]);
        let w = Ahead { clip: 1, path: String::new(), src: spy, stream: 1, next: 0, back: false, step: 2 };
        assert_eq!(w.bytes(), 64 * 36 * 4 * 2, "what is not known counts in full");
    }
    /// Player and source with a hold of the test.
    fn held(h: Hold) -> (Arc<Spy>, Arc<FrameServer>, Arc<Playback>) {
        let (spy, fs, p) = rig(&[90]);
        fs.set_hold(h);
        let pb = Playback::new(Arc::new(Document::new((*p).clone())), fs.clone());
        pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
        pb.seek(R.from_frame(20), false);
        (spy, fs, pb)
    }
    fn internal(kept: f64) -> Hold {
        Hold { volume: Box::new(|_| VolumeKind::Internal), kept: Duration::from_secs_f64(kept), ..Hold::default() }
    }
    const OVER: fn(&[Told]) -> bool = |v| v.last().is_some_and(|x| x.3 == 0);
    #[test]
    fn only_the_internal_disk_is_held() {
        // nobody said what volume it is on, a card, a server
        let other = |k: VolumeKind| Hold { volume: Box::new(move |_| k), ..Hold::default() };
        for h in [Hold::default(), other(VolumeKind::External), other(VolumeKind::Network)] {
            let (spy, fs, pb) = held(h);
            assert_eq!(told(&spy, 900, NOT_YET), []);
            assert!(fs.rests.lock().by.values().all(Vec::is_empty));
            pb.shutdown();
        }
    }
    #[test]
    fn a_hold_ends_by_itself() {
        let (spy, fs, pb) = held(internal(2.6));
        told(&spy, 10_000, SOME);
        let t = Instant::now();
        let v = told(&spy, 20_000, OVER);
        let took = t.elapsed().as_secs_f64();
        assert!(took > 2.0 && took < 6.0, "{took}");
        assert!(v.len() >= 3 && fs.rests.lock().by.is_empty(), "renewed until then, and nothing of it is left");
        // and does not begin again while nothing moves
        spy.all.lock().clear();
        assert_eq!(told(&spy, 800, NOT_YET), []);
        pb.shutdown();
    }
    #[test]
    fn what_is_let_go_of_is_not_held_again() {
        // a volume is released, the application goes into the background
        for away in [false, true] {
            let (spy, fs, pb) = held(internal(60.0));
            told(&spy, 10_000, SOME);
            let t = Instant::now();
            if away { fs.set_away(true) } else { drop(fs.release(Path::new("/"))) }
            assert!(OVER(&spy.all.lock()) && t.elapsed() < Duration::from_secs(1), "at once");
            // somebody else opens it again
            put(&fs, &spy);
            spy.all.lock().clear();
            assert!(told(&spy, 2600, NOT_YET).iter().all(|x| x.3 == 0), "not renewed");
            // in the background not even after a move
            pb.seek(R.from_frame(30), false);
            let v = told(&spy, 900, |v| v.iter().any(|x| x.3 != 0));
            assert_eq!(v.iter().any(|x| x.3 != 0), !away, "{v:?}");
            if away {
                fs.set_away(false);
                pb.invalidate();
                told(&spy, 10_000, |v| v.iter().any(|x| x.3 != 0 && x.2 == 31));
                assert!(spy.all.lock().iter().any(|x| x.2 == 31), "it is back");
            }
            pb.shutdown();
        }
        // another volume is released: this file stays with its window for the moment
        let (spy, fs, pb) = held(internal(60.0));
        told(&spy, 10_000, SOME);
        drop(fs.release(Path::new("/Volumes/CARD")));
        assert!(!OVER(&spy.all.lock()));
        pb.shutdown();
    }
    #[test]
    fn letting_go_wins_over_a_hold_that_is_just_made() {
        let (spy, fs, p) = rig(&[90]);
        let seq = p.active().unwrap().clone();
        let r = fs.reader(Priority::Interactive);
        let o = pn_render::RenderOpts::new(64, 36);
        let at = |k: i64| Some(Plan::build(&p, &seq, R.from_frame(20 + k), &o));
        let (h, rev) = r.resting().unwrap();
        assert_eq!(r.rest(rev, &h, &at, 1, 11, R), Some(1));
        // between the look at what is needed and the telling of it
        let midway = |k: i64| {
            if k > 1 {
                fs.set_away(true);
                fs.set_away(false);
            }
            at(k)
        };
        spy.all.lock().clear();
        assert_eq!(r.rest(rev, &h, &midway, 1, 11, R), None);
        assert!(spy.all.lock().iter().all(|x| x.3 == 0) && fs.rests.lock().by.is_empty());
        // afterwards it is not even opened again
        let (h, rev) = r.resting().unwrap();
        drop(fs.release(Path::new("/")));
        assert!(fs.open.lock().is_empty());
        assert_eq!(r.rest(rev, &h, &at, 1, 11, R), None);
        assert!(fs.open.lock().is_empty());
    }
    #[test]
    fn a_hot_mac_holds_nothing() {
        let hot = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let h = hot.clone();
        let (spy, fs, pb) = held(Hold { strained: Box::new(move || h.load(Relaxed)), ..internal(60.0) });
        told(&spy, 10_000, SOME);
        hot.store(true, Relaxed);
        let t = Instant::now();
        told(&spy, 20_000, OVER);
        assert!(OVER(&spy.all.lock()) && t.elapsed() < Duration::from_secs(8), "{:?}", t.elapsed());
        assert!(fs.rests.lock().by.is_empty());
        spy.all.lock().clear();
        pb.seek(R.from_frame(50), false);
        assert_eq!(told(&spy, 800, NOT_YET), [], "nor begins to");
        pb.shutdown();
    }
}
