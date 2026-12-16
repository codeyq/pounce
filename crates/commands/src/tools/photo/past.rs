//! The history of every photo: what was done to it, also before the project was opened. It lies beside the project (`versions::home`), neither in its file nor in the states
//! that undo has: one line for a step of each photo that it changed, with how the photo was then, as what is different from the line before. It follows the steps of the
//! document a moment after they are made, so that no edit waits for it.
use super::*;
use pn_model::named::{apply, diff};
use pn_model::{Document, HistoryItem};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// So many lines a photo has; the oldest go.
pub const MOST: usize = 100;
/// A file that is larger is none of these.
const MOST_BYTES: u64 = 1 << 30;
/// So long nothing is done before steps are written down, and the longest that they wait.
const QUIET: Duration = Duration::from_millis(400);
const WAITS: Duration = Duration::from_secs(2);

/// What every step of `photo op=edit` is called that nobody gave a name.
const DEVELOP: &str = "Develop";

/// How a photo was: its edit, how its file was developed, and what its group did.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Then {
    clip: Clip,
    frame: (u32, u32),
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    raw: serde_json::Map<String, Value>,
    turn: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    group: Option<GradeGroup>,
}
impl Then {
    fn of(p: &Project, s: &Sequence, c: &Clip) -> Then {
        let m = p.media.get(&c.media);
        let raw = m.filter(|m| m.is_raw_photo()).map(|m| settings::RAW.iter().filter_map(|r| Some((r.0.to_string(), decode::get(m, r.0)?))).collect());
        let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
        let group = group.map(|g| GradeGroup { name: String::new(), versions: vec![], version: String::new(), by_ai: Default::default(), ..g.clone() });
        Then { clip: ed::photo_edit(c), frame: (s.width, s.height), raw: raw.unwrap_or_default(), turn: m.map_or(0, |m| m.decode.turn), group }
    }
    /// The same for two that look alike, whatever numbers their nodes have.
    fn alike(&self) -> u64 {
        let mut t = Then { clip: ed::photo_edit_plain(&self.clip), ..self.clone() };
        if let Some(g) = &mut t.group {
            let pre = ed::photo_edit_plain(&Clip { grade: g.pre.take(), ..Default::default() });
            let post = ed::photo_edit_plain(&Clip { grade: g.post.take(), fx: std::mem::take(&mut g.fx), ..Default::default() });
            (g.pre, g.post, g.fx) = (pre.grade, post.grade, post.fx)
        }
        hash64(serde_json::to_string(&t).unwrap_or_default().as_bytes(), 0)
    }
}
/// A line of the file, up to its tab; behind that is how the photo was (`full`), or what is different from the line before.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Head {
    /// The photo, and the number of the step (the same in all photos that it changed).
    p: String,
    n: u64,
    at: u64,
    l: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    a: String,
    /// How it was: `Then::alike`, and to the letter.
    h: u64,
    x: u64,
    #[serde(skip_serializing_if = "no")]
    full: bool,
    /// It takes the place of the line before: a slider that was moved on.
    #[serde(skip_serializing_if = "no")]
    again: bool,
    /// How it was before the first step.
    #[serde(skip_serializing_if = "no")]
    start: bool,
}
fn no(b: &bool) -> bool {
    !b
}
struct Line {
    head: Head,
    body: Box<str>,
    /// The step of the document; 0: of an earlier session.
    serial: u64,
}
impl Line {
    fn row(&self, again: bool) -> String {
        format!("{}\t{}\n", serde_json::to_string(&Head { again, ..self.head.clone() }).unwrap_or_default(), self.body)
    }
}
/// How the photo was at a line.
fn built(lines: &[Line], i: usize) -> Option<Value> {
    let from = (0..=i).rev().find(|k| lines.get(*k).is_some_and(|l| l.head.full))?;
    let mut v: Value = serde_json::from_str(&lines[from].body).ok()?;
    for l in &lines[from + 1..=i] {
        apply(&mut v, &mut serde_json::from_str(&l.body).ok()?).ok()?
    }
    Some(v)
}
fn put_line(lines: &mut Vec<Line>, l: Line, again: bool) {
    if again {
        lines.pop();
    }
    lines.push(l);
    while lines.len() > MOST {
        match built(lines, 1) {
            Some(v) if !lines[1].head.full => {
                lines[1].body = v.to_string().into();
                lines[1].head.full = true
            }
            Some(_) => {}
            // (what cannot be read leads nowhere, up to the next one that says all of it)
            None => _ = lines.remove(1),
        }
        lines.remove(0);
    }
}
/// What a step is called in the history of one photo: without whose it is.
fn said(label: &str, name: &str, several: bool) -> String {
    match label.rsplit_once(" · ") {
        Some((what, of)) if of == name || several && of.contains(|c: char| c.is_ascii_digit()) => what.into(),
        _ => label.into(),
    }
}
/// Which slider a step moved: what is said beside its number. None: it says no number.
fn slider(label: &str) -> Option<(&str, &str)> {
    let (first, rest) = label.split_once(" · ").unwrap_or((label, ""));
    let (what, n) = first.rsplit_once(' ')?;
    let number = n.contains(|c: char| c.is_ascii_digit()) && n.chars().all(|c| c.is_ascii_digit() || "+-−.,%°K".contains(c));
    number.then_some((what, rest))
}
/// What a step of `photo op=edit` set, whose name is none of its own: "Set exposure, shadows". None: more than three things.
fn set_what(a: &Then, b: &Then) -> Option<String> {
    let (none, no_nodes) = (ParamSet::default(), vec![]);
    let mut v: Vec<String> = b.raw.iter().filter(|(k, x)| a.raw.get(*k) != Some(*x)).map(|(k, _)| k.clone()).collect();
    let mut differ = |x: &ParamSet, y: &ParamSet| v.extend(x.iter().chain(y.iter()).filter(|p| x.iter().find(|o| o.id == p.id) != y.iter().find(|o| o.id == p.id)).map(|p| p.id.to_string()));
    differ(&a.clip.video, &b.clip.video);
    let post = |t: &Then| t.group.as_ref().and_then(|g| g.post.clone());
    for (x, y) in [(a.clip.grade.clone(), b.clip.grade.clone()), (post(a), post(b))] {
        let (x, y) = (x.as_ref().map_or(&no_nodes, |g| &g.nodes), y.as_ref().map_or(&no_nodes, |g| &g.nodes));
        y.iter().enumerate().for_each(|(i, n)| differ(x.get(i).map_or(&none, |o| &o.params), &n.params))
    }
    // (how a value is to be taken is said by itself, the first time that it is set)
    v.retain(|k| !["keep_ends", "keep_hue", "tone_seen", "crop_stays"].contains(&k.as_str()));
    let fx = |t: &Then| t.clip.fx.iter().chain(t.group.iter().flat_map(|g| &g.fx)).cloned().collect::<Vec<_>>();
    let (x, y) = (fx(a), fx(b));
    let other = |e: &&Effect| x.iter().find(|o| o.kind == e.kind).map(|o| (&o.params, o.enabled)) != y.iter().find(|o| o.kind == e.kind).map(|o| (&o.params, o.enabled));
    v.extend(x.iter().chain(&y).filter(other).map(|e| e.kind.to_string()));
    v.sort();
    v.dedup();
    (1..=3).contains(&v.len()).then(|| format!("Set {}", v.join(", ")))
}
/// The photo, whatever number it has here (others who share the project may have given the same one).
fn key(p: &Project, media: Id) -> String {
    p.origins.of(media).map_or_else(|| media.to_string(), |o| format!("{:x}.{}", o.0, o.1))
}
/// Photos that look otherwise in `a` than in `b`.
/// The film has an album: of a timeline that is not read, its text says it (`"album": true`), and it is not read for it.
fn any_album(p: &Project) -> bool {
    // (each timeline asked once whether it is read)
    let parts = p.sequences.parted();
    parts.read.iter().any(|(_, q)| q.album) || parts.unread_have(&["\"album\": true"])
}
fn changed(b: &Project, a: &Project) -> Vec<(Photo, Photo)> {
    let old: HashMap<Id, &GradeGroup> = b.groups.iter().map(|g| (g.id, g)).collect();
    let does = |g: &GradeGroup| (g.pre.clone(), g.post.clone(), g.fx.clone(), g.white);
    let sets: HashSet<Id> = a.groups.iter().filter(|g| old.get(&g.id).is_none_or(|o| does(o) != does(g))).map(|g| g.id).collect();
    let files = !b.media.same(&a.media);
    let (mut out, mut seen) = (vec![], HashSet::new());
    // (an album that neither has read is the same in both, and is not read for it)
    let quiet = sets.is_empty() && !files;
    let ids: Vec<Id> = a.sequences.glances().filter(|g| g.album && !(quiet && a.sequences.same(&g.id, &b.sequences))).map(|g| g.id).collect();
    for s in ids.iter().filter_map(|i| a.sequences.get(i)).filter(|s| s.album) {
        // (what another size of the album does to its photos is nothing that a person did to them)
        let Some(o) = b.sequences.get(&s.id).filter(|o| o.album && (o.width, o.height) == (s.width, s.height)) else { continue };
        let same = Arc::ptr_eq(o, s);
        if same && sets.is_empty() && !files {
            continue;
        }
        let before: HashMap<Id, &ClipRef> = o.video.iter().flat_map(|t| &t.clips).map(|c| (c.id, c)).collect();
        for c in of_album(a, s) {
            let Some(was) = before.get(&c.id).filter(|w| w.media == c.media) else { continue };
            let file = || match (b.media.get(&c.media), a.media.get(&c.media)) {
                (Some(x), Some(y)) => !Arc::ptr_eq(x, y) && (x.decode.turn != y.decode.turn || x.decode.raw != y.decode.raw),
                _ => false,
            };
            let edit = || !Arc::ptr_eq(was, &c) && ed::photo_edit(was) != ed::photo_edit(&c);
            if (sets.contains(&c.group) || edit() || files && file()) && seen.insert(c.media) {
                out.push(((o.clone(), (*was).clone()), (s.clone(), c.clone())))
            }
        }
    }
    out
}
/// What is kept of the project that is open.
#[derive(Default)]
struct Kept {
    /// `Document::opened`.
    opened: u64,
    file: PathBuf,
    loaded: bool,
    sealed: Option<Arc<str>>,
    /// The last number of a step, and the lines of the file.
    n: u64,
    rows: usize,
    photos: HashMap<String, Vec<Line>>,
    /// Steps of the document that are written down, by serial, as they were then; and those that are none of a photo's history.
    seen: HashMap<u64, (u64, u64)>,
    passed: HashSet<u64>,
}
impl Kept {
    /// True: some of it is not locked.
    fn read(&mut self, file: &std::path::Path) -> bool {
        let Ok(text) = pn_base::bounded::text(file, MOST_BYTES) else { return false };
        for row in text.lines() {
            self.rows += 1;
            let opened;
            let row = if row.contains('\t') {
                row
            } else {
                let Some(t) = serde_json::from_str(row).ok().and_then(|v: Value| pn_model::sealed::line_opened(&v)) else { continue };
                opened = t;
                opened.trim_end()
            };
            // (one that was being written when the process died is none)
            let Some((head, body)) = row.split_once('\t').and_then(|(h, b)| Some((serde_json::from_str::<Head>(h).ok()?, b))) else { continue };
            self.n = self.n.max(head.n);
            let again = head.again;
            put_line(self.photos.entry(head.p.clone()).or_default(), Line { head, body: body.into(), serial: 0 }, again)
        }
        text.contains('\t')
    }
    /// What is kept is here, and lies where the project is now: it may have been saved under another name since, or locked.
    fn settle(&mut self, p: &Project, need: bool) -> Result<()> {
        let file = crate::versions::home(p).join("photos");
        if self.file.as_os_str().is_empty() {
            (self.file, self.sealed) = (file.clone(), p.sealed.clone())
        }
        let moved = self.file != file || self.sealed != p.sealed;
        if !self.loaded && (need || moved) {
            self.loaded = true;
            if !p.path.is_empty() && !self.file.exists() && !moved {
                crate::versions::settle(p)
            }
            // (a copy that was made of the file has what the file had)
            let copied = || pn_model::saves::projects_of(&p.uuid).into_iter().map(|d| d.join("photos")).filter(|f| f.exists()).max_by_key(|f| crate::versions::modified(f));
            let from = if self.file.exists() { Some(self.file.clone()) } else { copied() };
            // (a version that knows nothing of this locked the project)
            let bare = from.as_ref().is_some_and(|f| self.read(f)) && p.sealed.is_some();
            let live: usize = self.photos.values().map(Vec::len).sum();
            if bare || from.is_some_and(|f| f != file) || self.rows > 2 * live + 200 {
                return self.write_all(p, file);
            }
        }
        if moved { self.write_all(p, file) } else { Ok(()) }
    }
    fn write_all(&mut self, p: &Project, file: PathBuf) -> Result<()> {
        self.rows = self.copy(p, &file)?;
        (self.file, self.sealed) = (file, p.sealed.clone());
        Ok(())
    }
    /// All of it into the place of a project: how many lines that are.
    fn copy(&self, p: &Project, file: &std::path::Path) -> Result<usize> {
        let mut all: Vec<&Line> = self.photos.values().flatten().collect();
        if all.is_empty() {
            return Ok(0);
        }
        // (of a photo they stay in their order)
        all.sort_by_key(|l| l.head.n);
        let text = self.sealed_rows(p, all.iter().map(|l| l.row(false)).collect())?;
        crate::versions::settle(p);
        write_atomic(file, text.as_bytes())?;
        Ok(all.len())
    }
    fn sealed_rows(&self, p: &Project, rows: Vec<String>) -> Result<String> {
        match &p.sealed {
            None => Ok(rows.concat()),
            Some(id) => rows.iter().map(|r| Ok(pn_model::sealed::line(r, id, &p.uuid)? + "\n")).collect(),
        }
    }
    /// Steps that are new. True: there were some of photos.
    fn follow(&mut self, doc: &Document, since: u64) -> Result<bool> {
        let opened = doc.opened();
        if self.opened != opened {
            *self = Kept { opened, ..Default::default() }
        }
        let now = doc.snapshot();
        let first = !self.loaded;
        self.settle(&now, false)?;
        let hist = doc.history();
        let mark = |e: &HistoryItem| (e.version, hash64(e.label.as_bytes(), 0));
        let mut new = vec![];
        for (i, e) in hist.iter().enumerate() {
            if self.seen.get(&e.serial) == Some(&mark(e)) {
                continue;
            }
            // (those of earlier sessions are written down)
            if i > 0 && e.at >= since && !self.passed.contains(&e.serial) && let (Some(b), Some(a)) = (doc.state(i - 1), doc.state(i)) {
                new.push((i, b, a))
            } else {
                self.seen.insert(e.serial, mark(e));
            }
        }
        // (something was undone or opened meanwhile: the next time)
        let again = doc.history();
        if doc.opened() != opened || new.iter().any(|(i, ..)| again.get(*i).map(|e| e.serial) != Some(hist[*i].serial)) {
            return Ok(false);
        }
        let there: HashSet<u64> = hist.iter().map(|e| e.serial).collect();
        self.seen.retain(|k, _| there.contains(k));
        self.passed.retain(|k| there.contains(k));
        let mut rows = vec![];
        for (i, b, a) in &new {
            self.seen.insert(hist[*i].serial, mark(&hist[*i]));
            let list = changed(b, a);
            if !list.is_empty() {
                self.settle(&now, true)?;
                self.step(&hist[*i], b, a, &list, &mut rows)
            }
        }
        if rows.is_empty() {
            return Ok(first && self.loaded);
        }
        self.rows += rows.len();
        if !self.file.exists() || self.rows > 4 * self.photos.values().map(Vec::len).sum::<usize>() + 1000 {
            self.write_all(&now, self.file.clone())?
        } else {
            let text = self.sealed_rows(&now, rows)?;
            std::fs::OpenOptions::new().append(true).open(&self.file)?.write_all(text.as_bytes())?
        }
        Ok(true)
    }
    fn step(&mut self, e: &HistoryItem, b: &Project, a: &Project, list: &[(Photo, Photo)], rows: &mut Vec<String>) {
        let (start, n) = (self.n + 1, self.n + 2);
        self.n = n;
        for (old, new) in list {
            let key = key(a, new.1.media);
            let there = self.photos.get(&key).is_some_and(|l| !l.is_empty());
            // (how it came in is nothing that was done to it)
            if !there && settings::touched(b, &old.1).is_empty() && settings::touched(a, &new.1).is_empty() {
                continue;
            }
            let (t0, t1) = (Then::of(b, &old.0, &old.1), Then::of(a, &new.0, &new.1));
            let label = Some(&*e.label).filter(|l| *l == DEVELOP).and_then(|_| set_what(&t0, &t1)).unwrap_or_else(|| said(&e.label, &new.1.name, list.len() > 1));
            let (h0, h1) = (t0.alike(), t1.alike());
            let lines = self.photos.entry(key.clone()).or_default();
            let on = lines.last().is_some_and(|l| l.serial == e.serial);
            let known = lines.iter().any(|l| l.serial == 0 && (l.head.at, &l.head.l, l.head.h) == (e.at, &label, h1));
            let (Ok(v0), Ok(v1)) = (serde_json::to_value(&t0), serde_json::to_value(&t1)) else { continue };
            if !on && (h0 == h1 || known) {
                continue;
            }
            let (s0, s1) = (v0.to_string(), v1.to_string());
            let (x0, x1) = (hash64(s0.as_bytes(), 0), hash64(s1.as_bytes(), 0));
            if lines.is_empty() {
                let head = Head { p: key.clone(), n: start, at: e.at, h: h0, x: x0, full: true, start: true, ..Default::default() };
                let l = Line { head, body: s0.into(), serial: 0 };
                rows.push(l.row(false));
                lines.push(l)
            }
            let i = lines.len() - 1;
            let top = &lines[i].head;
            let same = lines[i].serial != 0 && top.h == h0 && top.a == e.actor && slider(&label).is_some_and(|s| slider(&top.l) == Some(s));
            let again = on || same;
            let from = if again { i.checked_sub(1).and_then(|i| built(lines, i)) } else { (top.x == x0).then_some(v0) };
            let (full, body) = match from {
                Some(v) => (false, diff(&v, &v1).to_string()),
                None => (true, s1),
            };
            let head = Head { p: key, n, at: e.at, l: label, a: e.actor.clone(), h: h1, x: x1, full, ..Default::default() };
            let l = Line { head, body: body.into(), serial: e.serial };
            rows.push(l.row(again));
            put_line(lines, l, again)
        }
    }
}
/// A line of the history of a photo.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: u64,
    /// As the step was called; empty: how it was before the first one (`start`).
    pub what: String,
    pub at: u64,
    pub actor: String,
    pub start: bool,
    /// It is like this now.
    pub current: bool,
}
#[derive(Default)]
struct Bell {
    /// Somebody waits for quiet; when the last edit was.
    waits: bool,
    at: Option<Instant>,
}
pub struct Past {
    me: Weak<Past>,
    doc: Weak<Document>,
    kept: Mutex<Kept>,
    bell: Mutex<Bell>,
    /// Which project is open, and since when.
    opened: AtomicU64,
    since: AtomicU64,
    rev: AtomicU64,
    told: RwLock<Vec<Box<dyn Fn() + Send + Sync>>>,
}
impl Past {
    pub fn of(doc: &Arc<Document>) -> Arc<Past> {
        let past = Arc::new_cyclic(|me| Past {
            me: me.clone(),
            doc: Arc::downgrade(doc),
            kept: Default::default(),
            bell: Default::default(),
            opened: AtomicU64::new(doc.opened()),
            since: AtomicU64::new(crate::versions::unix_now()),
            rev: AtomicU64::new(1),
            told: Default::default(),
        });
        let me = Arc::downgrade(&past);
        doc.listen(move |p, _| {
            if let Some((me, doc)) = me.upgrade().and_then(|m| Some((m.clone(), m.doc.upgrade()?))) {
                if me.opened.swap(doc.opened(), Ordering::AcqRel) != doc.opened() {
                    me.since.store(crate::versions::unix_now(), Ordering::Release)
                }
                // (of their text: none is read for it)
                if any_album(p) {
                    me.ring()
                }
            }
        });
        past
    }
    /// Something was edited: it is written down when it is quiet.
    fn ring(&self) {
        let mut b = self.bell.lock();
        b.at = Some(Instant::now());
        if std::mem::replace(&mut b.waits, true) {
            return;
        }
        let me = self.me.clone();
        let wait = move || {
            let began = Instant::now();
            loop {
                std::thread::sleep(QUIET / 4);
                let Some((me, doc)) = me.upgrade().and_then(|m| Some((m.clone(), m.doc.upgrade()?))) else { return };
                let mut b = me.bell.lock();
                let quiet = b.at.is_none_or(|t| t.elapsed() >= QUIET) || began.elapsed() > WAITS;
                if quiet && doc.gesture_base().is_none() {
                    b.waits = false;
                    drop(b);
                    return me.catch_up();
                }
            }
        };
        if std::thread::Builder::new().name("photo history".into()).spawn(wait).is_err() {
            b.waits = false
        }
    }
    /// Everything that was done until now is written down. (Not for the interface thread.)
    pub fn catch_up(&self) {
        let Some(doc) = self.doc.upgrade() else { return };
        if doc.gesture_base().is_some() || !any_album(&doc.snapshot()) {
            return;
        }
        match self.kept.lock().follow(&doc, self.since.load(Ordering::Acquire)) {
            Ok(false) => return,
            Ok(true) => {}
            Err(e) => logw!("photo history", "{e:#}"),
        }
        self.tell()
    }
    fn tell(&self) {
        self.rev.fetch_add(1, Ordering::AcqRel);
        self.told.read().iter().for_each(|f| f())
    }
    /// Called when there is something new, on any thread.
    pub fn listen(&self, f: impl Fn() + Send + Sync + 'static) {
        self.told.write().push(Box::new(f))
    }
    /// Changes when there is something new.
    pub fn rev(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }
    /// The history of a photo, newest first, as far as it is written down. None: not now, it is being read or written (`listen` tells).
    pub fn rows(&self, p: &Project, s: &Sequence, c: &Clip) -> Option<Vec<Row>> {
        let k = self.kept.try_lock()?;
        let doc = self.doc.upgrade()?;
        if !k.loaded || k.opened != doc.opened() {
            drop(k);
            let me = self.me.clone();
            _ = std::thread::Builder::new().name("photo history".into()).spawn(move || me.upgrade().map(|m| m.load()));
            return None;
        }
        Some(k.rows(p, s, c))
    }
    fn load(&self) {
        let Some(doc) = self.doc.upgrade() else { return };
        self.catch_up();
        let new = {
            let mut k = self.kept.lock();
            let was = k.loaded && k.opened == doc.opened();
            if let Err(e) = k.settle(&doc.snapshot(), true) {
                logw!("photo history", "{e:#}")
            }
            !was
        };
        if new {
            self.tell()
        }
    }
    /// A copy of the project was saved: it has the history too.
    pub fn copied(&self, p: &Project) {
        self.load();
        if let Err(e) = self.kept.lock().copy(p, &crate::versions::home(p).join("photos")) {
            logw!("photo history", "{e:#}")
        }
    }
    /// How a photo was at a step, and what that was called. `about`: else at the last one before.
    fn then(&self, p: &Project, media: Id, n: u64, about: bool) -> Option<(String, Then)> {
        let k = self.kept.lock();
        let lines = k.photos.get(&key(p, media))?;
        let i = lines.iter().rposition(|l| l.head.n == n || about && l.head.n < n)?;
        Some((lines[i].head.l.clone(), serde_json::from_value(built(lines, i)?).ok()?))
    }
}
impl Kept {
    fn rows(&self, p: &Project, s: &Sequence, c: &Clip) -> Vec<Row> {
        let Some(lines) = self.photos.get(&key(p, c.media)) else { return vec![] };
        let now = Then::of(p, s, c).alike();
        let at = lines.iter().rposition(|l| l.head.h == now);
        let row = |(i, l): (usize, &Line)| Row { id: l.head.n, what: l.head.l.clone(), at: l.head.at, actor: l.head.a.clone(), start: l.head.start, current: Some(i) == at };
        lines.iter().enumerate().map(row).rev().collect()
    }
}
fn one(p: &Project, a: &Args) -> Result<Photo> {
    let mut list = photos(p, a)?;
    ensure!(list.len() == 1, "the history of one photo at a time: ids names {}", list.len());
    Ok(list.remove(0))
}
pub(super) fn history(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let (s, c) = one(&p, a)?;
    app.past.load();
    let rows = app.past.kept.lock().rows(&p, &s, &c);
    let step = |r: &Row| {
        let mut o = json!({"id": r.id, "what": if r.start { "Start" } else { r.what.as_str() }, "when": sys::local_time(r.at as i64)});
        if !r.actor.is_empty() {
            o["by"] = json!(r.actor)
        }
        if r.current {
            o["current"] = json!(true)
        }
        o
    };
    Ok(json!({"photo": cid(c.id), "name": c.name, "steps": rows.iter().map(step).collect::<Vec<_>>()}).into())
}
pub(super) fn go_back(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let n = a.i64("step").filter(|n| *n > 0).context("step: the id of a step, as photo(op=history, ids) lists them")? as u64;
    let list = photos(&p0, a)?;
    // (what is only looked at is in the list already)
    if !App::on_a_draft() {
        app.past.load()
    }
    let to: Vec<(Photo, String, Then)> = list.into_iter().filter_map(|x| app.past.then(&p0, x.1.media, n, false).map(|(l, t)| (x, l, t))).collect();
    let Some((first, what, _)) = to.first() else { bail!("no step {n} is in the history: photo(op=history, ids) lists what there is") };
    let alone = a.bool("alone") == Some(true);
    let whose = if to.len() > 1 { format!("{} photos", to.len()) } else { first.1.name.clone() };
    let label = format!("Back to {} · {whose}", if what.is_empty() { "Start" } else { what.as_str() });
    // the photos of their groups have what the group had then; what is of each alone stays
    let photos: Vec<Photo> = to.iter().map(|x| x.0.clone()).collect();
    let with_them: HashSet<Id> = to.iter().filter(|(x, _, t)| !alone && x.1.group != 0 && t.clip.group == x.1.group).map(|x| x.0.1.group).collect();
    let mates: Vec<(Photo, Option<Then>)> = sets::mates(&p0, &photos).into_iter().filter(|x| with_them.contains(&x.1.group)).map(|x| {
        let t = app.past.then(&p0, x.1.media, n, true).map(|t| t.1).filter(|t| t.clip.group == x.1.group);
        (x, t)
    }).collect();
    let (r, made) = pn_model::steps_made(|| app.mutate(a, &label, |p| {
        for ((s, c), _, t) in &to {
            put(p, s.id, c, t, alone)?
        }
        for ((s, c), t) in &mates {
            if let Some((t, g)) = t.as_ref().and_then(|t| Some((t, t.group.as_ref()?))) {
                let mut m = MediaItem::clone(p.media.get(&c.media).with_context(|| format!("media:{}", c.media))?);
                t.raw.iter().filter(|x| decode::get(&m, x.0).is_some()).map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>().iter().try_for_each(|(k, v)| decode::set_json(&mut m, k, v))?;
                let clip = Clip { media: c.media, ..t.clip.clone() };
                copy::with_the_set(p, s.id, c, (&clip, t.frame, &m, g))?
            }
        }
        Ok(())
    }));
    let (_, info) = r?;
    app.past.kept.lock().passed.extend(made);
    if !app.rehearsing(a) {
        parts::find(app, c, &photos.iter().chain(mates.iter().map(|x| &x.0)).map(|x| (x.0.id, x.1.id)).collect::<Vec<_>>())
    }
    let mut o = json!({"photos": photos.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>(), "step": n, "what": if what.is_empty() { "Start" } else { what.as_str() }});
    if !mates.is_empty() {
        o["changed_with_their_group"] = json!(mates.iter().map(|x| cid(x.0.1.id)).collect::<Vec<_>>())
    }
    Ok(with(info, o).into())
}
/// A photo is as it was, and so is its group, where it was in this one. `alone`: the group stays as it is, and the photo leaves it if that looks otherwise now.
fn put(p: &mut Project, album: Id, c: &Clip, t: &Then, alone: bool) -> Result<()> {
    let was = p.media.get(&c.media).cloned().with_context(|| format!("media:{}", c.media))?;
    let raw: Vec<_> = t.raw.iter().filter(|(k, v)| decode::get(&was, k).is_some_and(|n| n != **v)).collect();
    if was.decode.turn != t.turn || !raw.is_empty() {
        let m = p.media_mut(c.media)?;
        if m.decode.turn != t.turn {
            m.set_turn(t.turn)
        }
        raw.into_iter().try_for_each(|(k, v)| decode::set_json(m, k, v))?
    }
    let mut then = t.clip.clone();
    let alike = |g: Option<GradeGroup>| Then { group: g, ..Default::default() }.alike();
    let now = p.seq(album).map(|s| Then::of(p, s, c).group).unwrap_or_default();
    let parts = then.group != c.group || alone && alike(now) != alike(t.group.clone());
    if !parts {
        ed::photo_as(p, album, c.id, &then, t.frame)?;
        return match &t.group {
            Some(g) if !alone => ed::group_as(p, c.group, g),
            _ => Ok(()),
        };
    }
    // it is by itself then, and looks as it did
    if c.group != 0 {
        ed::ungroup_clips(p, album, &[c.id])?
    }
    let Some(g) = &t.group else {
        then.group = 0;
        return ed::photo_as(p, album, c.id, &then, t.frame);
    };
    let id = p.new_id();
    p.groups.push(GradeGroup { id, ..Default::default() });
    ed::group_as(p, id, g)?;
    then.group = id;
    ed::photo_as(p, album, c.id, &then, t.frame)?;
    let fx = p.groups.iter().find(|g| g.id == id).map(|g| g.fx.clone()).unwrap_or_default();
    ed::collapse_groups(p, album, &[c.id])?;
    let mut own = Clip { fx, ..Default::default() };
    ed::fresh_ids(p, &mut own);
    p.clip_mut(album, c.id)?.fx.extend(own.fx);
    p.groups.retain(|g| g.id != id);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steps_are_called_without_whose_they_are() {
        assert_eq!(said("Exposure +0.50 · Sky · a.nef", "a.nef", false), "Exposure +0.50 · Sky");
        assert_eq!(said("曝光 +0.50 · 分组 3 张", "a.nef", true), "曝光 +0.50");
        assert_eq!(said("Exposure +0.50 · Sky", "a.nef", true), "Exposure +0.50 · Sky");
        assert_eq!(slider("Exposure +0.50 · Sky"), slider("Exposure −1.20 · Sky"));
        assert_ne!(slider("Exposure +0.50 · Sky"), slider("Exposure +0.50"));
        assert_eq!((slider("Paste"), slider("Edit photos"), slider("Crop 4:5")), (None, None, None));
    }
}
