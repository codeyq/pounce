//! The undo history on disk (G-62, 7.6): it outlives the session and a crash. One file per project (`kept`); every line is a step, stored as what it
//! changed, so a file of 500 steps is hardly larger than the project. A line with a job (`came`) is none: the job came into the queue by no step
//! (`Document::queue_in`), and every step that stands before it has it from there on. Each line says by what its state is known (`v`, `known`): a state that does not
//! come out as that when it is put together again is none, and the others stay (`back`). What cannot be read is put aside and not written over.
use crate::*;
use pn_model::doc::Step;
pub(crate) use pn_model::named::{apply, diff};
use pn_model::queue::Came;
use pn_model::{Project, new_uuid};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::Duration;

mod back;
mod kept;
mod known;
mod older;
pub(crate) use kept::forget;
use known::{Known, apart_of, between, line_of};

/// Steps that are kept across sessions.
const KEEP: usize = 500;
/// How long it may take to put them together when a project is opened.
const PATIENCE: Duration = Duration::from_secs(4);
/// Which version wrote a line.
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn file_of(p: &Project) -> PathBuf {
    crate::versions::home(p).join(kept::NAME)
}
// ------------------------------------------------------------------ writing
fn key(i: &pn_model::HistoryItem) -> (u64, u64) {
    (i.serial, i.version)
}
/// The steps that are kept across sessions, and how many older ones there are.
fn newest(doc: &pn_model::Document) -> (Vec<pn_model::HistoryItem>, usize) {
    let mut items = doc.history();
    let skip = items.len().saturating_sub(KEEP);
    (items.split_off(skip), skip)
}
/// A step in the file: which one, by serial and version (a step whose state was replaced, by a drag or a repeated key, is written again), and what its line knows its state by.
type Written = ((u64, u64), u64);
/// Writes the history of one document as it grows. Not for the interface thread: states are serialised.
#[derive(Default)]
pub struct Steps {
    file: PathBuf,
    /// What that file was when it was read or written here last: where it is another one, somebody else writes in it.
    left: Option<kept::Left>,
    /// Counts projects (`Document::opened`).
    opened: u64,
    written: Vec<Written>,
    /// The state after the last of them; None: of one that is open beside.
    last: Option<Arc<Known>>,
    /// The next line says what is said apart of the state that it goes on from (`known::APART`).
    says: bool,
    /// The current state when it was looked at last: what its line says of it is so.
    seen: Weak<Project>,
    lines: usize,
    /// How many of the jobs that came by no step are in the file (`Document::came`).
    came: usize,
    /// The file has steps that are not in this history: it is put aside before another one takes its place.
    keeps: bool,
    /// Files that were put aside and whose steps are all in this history: they go when that is written.
    over: Vec<PathBuf>,
    /// How long the next `bring_back` may take, where that is not `PATIENCE` (tests).
    patience: Option<Duration>,
    /// Of projects that are open beside this one.
    beside: HashMap<u64, Steps>,
}
impl Steps {
    /// Append what is new; start over when the file does not fit the document.
    pub fn write(&mut self, doc: &pn_model::Document) -> Result<()> {
        let now = doc.snapshot();
        let file = file_of(&now);
        // (the steps of a project that is locked are in no file)
        if now.sealed.is_some() {
            *self = Steps { beside: std::mem::take(&mut self.beside), ..Default::default() };
            let _ = file.parent().map(forget);
            return Ok(());
        }
        self.follow(doc);
        if self.opened != doc.opened() || self.file.as_os_str().is_empty() {
            // another project was opened, by an agent perhaps
            if let Err(e) = self.bring_back(doc) {
                logd!("steps", "{e:#}");
                // (while something is dragged nothing is put before it: at the next write, and until then the file is as it was)
                if doc.gesture_base().is_some() {
                    return Ok(());
                }
            }
        } else if self.file.parent() != file.parent() && file.with_file_name(self.file.file_name().unwrap_or_default()).exists() {
            // saved for the first time: what was kept came along
            self.file = file.with_file_name(self.file.file_name().unwrap_or_default());
        }
        // (one of its own, where two write the history of one film)
        let file = if self.file.parent() == file.parent() { self.file.clone() } else { file };
        let then = doc.changes();
        match self.append(doc, &file) {
            Ok(true) => Ok(()),
            // (somebody edits while it is read: what does not fit then is nothing yet, and a write comes with every edit)
            Ok(false) if doc.changes() != then && self.file == file && !self.written.is_empty() => Ok(()),
            Ok(false) => self.rewrite(doc, file),
            Err(e) => {
                // (what could not be written is in no line: the next one does not go on from it, and all is written anew)
                self.written.clear();
                Err(e)
            }
        }
    }
    /// What is new goes behind what is there. False: the file does not fit the document, or somebody else has written in it; then nothing has been done.
    fn append(&mut self, doc: &pn_model::Document, file: &Path) -> Result<bool> {
        let came = doc.came();
        // the newest ones: of a long session there are more in memory than are kept across sessions
        let (items, skip) = newest(doc);
        let first = items.first().map(key).unwrap_or_default();
        let mut written = self.written.clone();
        let mut last = self.last.clone();
        let at = written.iter().position(|s| s.0 == first);
        let (Some(at), true) = (at, self.file == file && self.lines < 4 * KEEP && self.left.is_some() && kept::left(file) == self.left) else { return Ok(false) };
        let mut same = written[at..].iter().zip(&items).take_while(|(a, b)| a.0 == key(b)).count();
        // (the state that is open changes where it stands, with no version of its own: where that is something its line knows it by, the line is written anew)
        if let Some(i) = items.iter().position(|i| i.current).filter(|i| *i < same) {
            let Some(p) = doc.state(skip + i) else { return Ok(false) };
            if !std::ptr::eq(self.seen.as_ptr(), Arc::as_ptr(&p)) {
                match Known::of(p.clone(), last.as_deref())?.all == written[at + i].1 {
                    true => self.seen = Arc::downgrade(&p),
                    false => same = i,
                }
            }
        }
        if same == 0 {
            return Ok(false);
        }
        let mut out = String::new();
        let new = came.get(self.came..).unwrap_or_default();
        for c in new {
            out += &format!("{}\n", json!({"came": c}));
        }
        let cut = at + same < written.len();
        if cut {
            // steps that were undone and then replaced, or that went on
            out += &format!("{}\n", json!({"cut": at + same}));
            written.truncate(at + same);
        }
        let mut says = self.says;
        if cut || !new.is_empty() {
            let Some(p) = doc.state(skip + same - 1) else { return Ok(false) };
            let k = Known::of(p, last.as_deref())?;
            // (what the next line goes on from is what its line says, or nothing comes of it at the next start; jobs that came are in it here, and in the line by themselves)
            if came.is_empty() && k.all != written[at + same - 1].1 {
                return Ok(false);
            }
            (last, says) = (Some(Arc::new(k)), true)
        }
        let mut lines = new.len() + cut as usize;
        let mut seen = None;
        for (i, e) in items.iter().enumerate().skip(same) {
            let (Some(p), Some(was)) = (doc.state(skip + i), last.take()) else { return Ok(false) };
            let mut o = json!({"label": e.label, "actor": e.actor, "at": e.at});
            if std::mem::take(&mut says) {
                o["is"] = apart_of(&was.p)?
            }
            o["d"] = between(&was.p, &p)?;
            let k = Known::of(p, Some(&was))?;
            (o["v"], o["on"], o["by"]) = (json!(k.all), json!(k.p.active_sequence), json!(VERSION));
            out += &format!("{o}\n");
            if e.current {
                seen = Some(Arc::downgrade(&k.p))
            }
            written.push((key(e), k.all));
            last = Some(Arc::new(k));
            lines += 1;
        }
        if out.is_empty() {
            return Ok(true);
        }
        // (nobody else writes in it as long as this is held)
        let Some(_turn) = kept::turn(file, self.left) else { return Ok(false) };
        pn_base::output::append_own(file, out.as_bytes())?;
        self.left = self.left.map(|(ino, n)| (ino, n + out.len() as u64));
        (self.written, self.last, self.lines, self.came, self.says) = (written, last, self.lines + lines, came.len(), says);
        if let Some(s) = seen {
            self.seen = s
        }
        Ok(true)
    }
    /// Another project may have the place: what is written of each is known.
    fn follow(&mut self, doc: &pn_model::Document) {
        let now = doc.opened();
        if self.opened == now {
            return;
        }
        let mut beside = std::mem::take(&mut self.beside);
        let was = std::mem::take(self);
        if !was.file.as_os_str().is_empty() {
            beside.insert(was.opened, Steps { last: None, ..was });
        }
        let open: Vec<u64> = doc.open_projects().into_iter().map(|p| p.id).collect();
        beside.retain(|k, _| open.contains(k));
        if let Some(mut s) = beside.remove(&now) {
            // (what the last step in the file led to; where that is not what its line says the file is written anew)
            let hist = doc.history();
            let last = s.written.last().and_then(|w| Some((hist.iter().position(|i| key(i) == w.0)?, w.1)));
            let last = last.and_then(|(i, all)| Known::of(doc.state(i)?, None).ok().filter(|k| k.all == all || !doc.came().is_empty()));
            match last {
                Some(k) => (s.last, s.says) = (Some(Arc::new(k)), true),
                None => s.written.clear(),
            }
            *self = s
        }
        self.beside = beside;
    }
    fn rewrite(&mut self, doc: &pn_model::Document, file: PathBuf) -> Result<()> {
        // a state that cannot be read back is no step any more: then once more without it
        let mut r = Ok(());
        for _ in 0..KEEP {
            let (n, then) = (doc.undo_trouble().lost, doc.changes());
            r = self.rewrite_once(doc, &file);
            // (nor is one that somebody took away while it was read)
            if r.is_ok() || doc.undo_trouble().lost == n && doc.changes() == then {
                break;
            }
        }
        if r.is_err() {
            // (what is not in the file is not counted as written)
            self.written.clear()
        }
        r
    }
    fn rewrite_once(&mut self, doc: &pn_model::Document, file: &Path) -> Result<()> {
        let was = std::mem::take(self);
        let here = was.file.parent() == file.parent();
        let Steps { keeps, over, left, beside, .. } = was;
        *self = Steps { file: file.into(), opened: doc.opened(), came: doc.came().len(), keeps, over, left, beside, ..Default::default() };
        let (items, skip) = newest(doc);
        let mut out = String::new();
        for (i, e) in items.iter().enumerate() {
            let p = doc.state_at(skip + i)?;
            let k = Known::of(p, self.last.as_deref())?;
            let mut o = json!({"label": e.label, "actor": e.actor, "at": e.at, "v": k.all, "on": k.p.active_sequence, "by": VERSION});
            out += &match &self.last {
                None => line_of(o, &k.p)?,
                Some(last) => {
                    o["d"] = between(&last.p, &k.p)?;
                    o.to_string()
                }
            };
            out.push('\n');
            if e.current {
                self.seen = Arc::downgrade(&k.p)
            }
            self.written.push((key(e), k.all));
            self.last = Some(Arc::new(k));
            self.lines += 1;
        }
        crate::versions::settle(&doc.snapshot());
        let home = file.parent().context("no folder")?;
        std::fs::create_dir_all(home)?;
        let there = kept::left(file);
        let turn = kept::turn(file, self.left);
        // (what is known of what lies there is so of the folder that was read, also where that has come along under another name)
        let here = here || there.is_some() && there == self.left;
        if there.is_some() && turn.is_none() {
            // another session writes in it: each has a file of its own from now on
            self.file = kept::another(home)
        } else if there.is_some() && self.keeps && items.len() < KEEP {
            let to = kept::aside(file)?;
            logi!("steps", "steps of earlier sessions that are not in the history are kept as {}", to.display())
        }
        self.keeps = false;
        write_atomic(&self.file, out.as_bytes())?;
        self.left = kept::left(&self.file);
        for f in std::mem::take(&mut self.over).iter().filter(|_| here).filter_map(|f| Some(home.join(f.file_name()?))).filter(|f| *f != self.file) {
            let _ = std::fs::remove_file(f);
        }
        kept::few(&self.file);
        Ok(())
    }
    // -------------------------------------------------------------- reading
    /// The project was opened: put the steps of earlier sessions around its state. Returns how many came back.
    pub fn bring_back(&mut self, doc: &pn_model::Document) -> Result<usize> {
        let patience = self.patience.take().unwrap_or(PATIENCE);
        *self = Steps { opened: doc.opened(), beside: std::mem::take(&mut self.beside), ..Default::default() };
        let Some(first) = doc.history().first().map(|i| i.serial) else { return Ok(0) };
        let p = doc.begun().context("the history changed")?;
        let path = file_of(&p);
        if p.sealed.is_some() || path.parent().is_none_or(|h| kept::all(h).is_empty()) {
            return Ok(0);
        }
        let here = Known::of(p, None)?;
        // (work that a session had not saved when it died is kept with every edit, its step a moment later: it goes on from the last one that is there)
        let ahead = doc.opened_ahead().then(|| doc.history().first().map(|i| json!({"label": i.label, "actor": i.actor, "at": i.at, "v": here.all, "by": VERSION}))).flatten();
        let back::Back { past, own, next, goes_on, keeps, over, ahead } = back::of(&path, &here, ahead, &mut self.left, std::time::Instant::now() + patience);
        // (until it is all here the file is not written over: it is put aside, and looked at again at the next start)
        (self.file, self.lines, self.keeps) = (path, 4 * KEEP, true);
        let (n, m) = (past.len(), next.len());
        if n + m == 0 && goes_on.is_none() {
            self.keeps = keeps;
            return Ok(0);
        }
        if !doc.adopt(first, past, own.step(Project::default()), next) {
            // (asked again with the next step)
            self.file = PathBuf::new();
            bail!("another project was opened, or something is dragged")
        }
        (self.keeps, self.over) = (keeps, over);
        // (that is written at once: the film may be left as it is, and is in no line yet)
        if ahead {
            if let Err(e) = self.rewrite(doc, self.file.clone()) {
                logw!("steps", "{e:#}")
            }
            return Ok(n);
        }
        let hist = doc.history();
        // redo steps come back only to a document that was not edited since
        let adopted = if hist.len() == n + 1 + m { n + 1 + m } else { n + 1 };
        // (a file that is not all of it as it was written is written anew)
        let Some((from, marks, count)) = goes_on else { return Ok(n) };
        let mut keys = vec![(0, 0); from];
        keys.extend(hist.iter().take(adopted).map(key));
        // (jobs have come since it was opened: the line of that state is not how it looks any more)
        if let Some(s) = keys.get_mut(from + n).filter(|_| !doc.came().is_empty()) {
            s.1 = 0
        }
        keys.resize(marks.len(), (0, 0));
        // (what the last line leads to: the last step that was undone, else the state that is open)
        let last = match adopted < n + 1 + m || m == 0 {
            true => here,
            false => Known::of(doc.state(adopted - 1).context("the history changed")?, Some(&here))?,
        };
        (self.written, self.last, self.says, self.lines) = (keys.into_iter().zip(marks).collect(), Some(Arc::new(last)), true, count);
        Ok(n)
    }
}

#[cfg(test)]
#[path = "steps/tests/proof.rs"]
mod proof;
#[cfg(test)]
mod tests {
    use super::*;
    /// A state as the versions before this one made a value of it, and what they knew it by.
    fn value_of(p: &Project) -> Result<Value> {
        Ok(serde_json::to_value(p)?)
    }
    fn hash_of(v: &Value) -> u64 {
        let Some(o) = v.as_object() else { return 0 };
        let mut h = 0;
        for (k, x) in o.iter().filter(|(k, _)| *k != "name") {
            h = hash64(x.to_string().as_bytes(), hash64(k.as_bytes(), h));
        }
        h
    }
    #[test]
    fn differences_round_trip() {
        let pairs = [
            (json!({"a": 1, "b": [1, 2, 3]}), json!({"a": 2, "b": [1, 9, 3], "c": {"d": null}})),
            (json!([{"id": 1}, {"id": 2}, {"id": 3}]), json!([{"id": 1}, {"id": 3}])),
            (json!([{"id": 1, "x": [0.1, 0.2]}, {"id": 2}]), json!([{"id": 1, "x": [0.1, 0.25]}, {"id": 2, "n": "z"}])),
            (json!({"gone": 1, "r": 2, "x": [1]}), json!({"r": {"r": 3}, "x": null})),
            (json!([]), json!([1, 2])),
            (json!(null), json!({"k": []})),
        ];
        for (a, b) in pairs {
            for (a, b) in [(&a, &b), (&b, &a)] {
                let (mut v, mut d) = (a.clone(), diff(a, b));
                apply(&mut v, &mut d).unwrap();
                assert_eq!(&v, b);
            }
        }
        assert!(diff(&json!([1, {"a": 2}]), &json!([1, {"a": 2}])).is_null());
    }
    #[test]
    fn steps_that_go_on_are_written_again() {
        // two presses of a key in one step, a drag, with the journal in between (A-40)
        let dir = std::env::temp_dir().join(format!("pounce-steps-merged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for more in [false, true] {
            let file = dir.join(format!("{more}.pounce"));
            let d = pn_model::Document::new(Project::default());
            let mut s = Steps::default();
            let nits = |p: &mut Project, v: f32| {
                p.color.peak_nits = v;
                Ok(())
            };
            let set = |label: &str, key: &str, v: f32| d.edit(label, key, |p| nits(p, v)).unwrap();
            for (label, key, v) in [("first", "", 200.0), ("nudge", "nudge", 300.0), ("nudge", "nudge", 400.0)] {
                set(label, key, v);
                s.write(&d).unwrap();
            }
            d.gesture_begin("drag");
            for v in [500.0, 600.0] {
                d.gesture(|p| nits(p, v)).unwrap();
                s.write(&d).unwrap();
            }
            d.gesture_commit();
            if more {
                set("last", "", 700.0);
            }
            s.write(&d).unwrap();
            d.save(Some(&file)).unwrap();
            s.write(&d).unwrap();
            let states = |d: &pn_model::Document| {
                let h = d.history();
                h.iter().enumerate().map(|(i, e)| (e.label.clone(), d.state(i).unwrap().color.peak_nits)).collect::<Vec<_>>()
            };
            let other = pn_model::Document::default();
            other.open(&file).unwrap();
            let n = 3 + more as usize;
            assert_eq!(Steps::default().bring_back(&other).unwrap(), n);
            assert_eq!((states(&other), states(&other).len()), (states(&d), n + 1));
            let _ = std::fs::remove_file(file_of(&d.snapshot()));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
    /// Steps that the version before this one kept come back, and what they lead to is of this one.
    #[test]
    fn steps_of_the_version_before_come_back() {
        let dir = std::env::temp_dir().join(format!("pounce-steps-before-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("before.pounce");
        let d = pn_model::Document::new(Project::default());
        for v in [200.0, 300.0] {
            d.edit("nits", "", |p| {
                p.color.peak_nits = v;
                Ok(())
            })
            .unwrap();
        }
        d.save(Some(&file)).unwrap();
        // as that one wrote them
        let (mut out, mut last) = (String::new(), Value::Null);
        for (i, e) in d.history().iter().enumerate() {
            let mut v = value_of(&d.state(i).unwrap()).unwrap();
            v["minor"] = json!(pn_model::FORMAT_MINOR - 1);
            let mut o = json!({"label": e.label, "actor": e.actor, "at": e.at, "h": hash_of(&v)});
            if i == 0 { o["full"] = v.clone() } else { o["d"] = diff(&last, &v) }
            out += &format!("{o}\n");
            last = v;
        }
        let kept = file_of(&d.snapshot());
        std::fs::create_dir_all(kept.parent().unwrap()).unwrap();
        std::fs::write(&kept, out).unwrap();
        let other = pn_model::Document::default();
        other.open(&file).unwrap();
        let mut s = Steps::default();
        assert_eq!(s.bring_back(&other).unwrap(), 2);
        let of = |d: &pn_model::Document| (0..d.history().len()).map(|i| d.state(i).unwrap()).map(|p| (p.minor, p.color.peak_nits)).collect::<Vec<_>>();
        assert_eq!(of(&other), [100.0, 200.0, 300.0].map(|n| (pn_model::FORMAT_MINOR, n)));
        // and it goes on from there, in this version's words
        other.edit("nits", "", |p| {
            p.color.peak_nits = 400.0;
            Ok(())
        })
        .unwrap();
        s.write(&other).unwrap();
        other.save(None).unwrap();
        s.write(&other).unwrap();
        let third = pn_model::Document::default();
        third.open(&file).unwrap();
        assert_eq!(Steps::default().bring_back(&third).unwrap(), 3);
        let _ = std::fs::remove_file(kept);
        let _ = std::fs::remove_dir_all(dir);
    }
    /// A film of many timelines (`core-scale`): what the window writes of every step, and what it takes back when the film is opened again, reads no timeline
    /// that nobody used; what comes back is what comes back of the film read whole, step by step.
    #[test]
    fn steps_of_a_film_whose_timelines_are_read_later() {
        let dir = std::env::temp_dir().join(format!("pounce-steps-later-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("Later.pounce");
        let mut p = Project::for_new();
        let r = FrameRate::new(25, 1);
        for n in 0..12 {
            let clips = (0..6i64).map(|i| { let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("t{i}"), start: r.from_frame(50 * i), dur: r.from_frame(50), ..Default::default() }; c.gen_params.set_text("text", "x"); Arc::new(c) }).collect();
            let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
            p.active_sequence = p.add_sequence(Sequence { name: format!("Reel {n}"), rate: r, width: 320, height: 180, video: vec![t], ..Default::default() });
        }
        pn_model::Document::new(p).save(Some(&file)).unwrap();
        let app = App::new(Engine::new());
        app.engine.doc.open(&file).unwrap();
        let d = &app.engine.doc;
        let first = d.snapshot();
        let ids: Vec<Id> = first.sequences.all_keys().copied().collect();
        let unread = |p: &Project| p.sequences.unread();
        assert_eq!(unread(&first), 11);
        let c = |t: &str, a: Value| app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
        let mut s = Steps::default();
        let tl = |i: usize| format!("timeline:{}", ids[i]);
        // of the open timeline, then of one that this reads, one that goes, one that is made, a step that is undone and one in its place
        for (t, a) in [
            ("marker", json!({"op": "add", "at": "1", "name": "m"})),
            ("marker", json!({"op": "add", "at": "1", "name": "n"})),
            ("marker", json!({"op": "add", "at": "2", "name": "there", "timeline": tl(3)})),
            ("timeline", json!({"op": "delete", "timeline": tl(5)})),
            ("timeline", json!({"op": "create", "name": "New", "rate": "25"})),
            ("history", json!({"op": "undo"})),
            ("marker", json!({"op": "add", "at": "3", "name": "o"})),
            ("history", json!({"op": "undo"})),
        ] {
            c(t, a);
            s.write(d).unwrap();
        }
        assert_eq!(unread(&first), 10, "one was used (3), and one of those that nobody read went (5)");
        d.save(None).unwrap();
        s.write(d).unwrap();
        assert_eq!(unread(&first), 10);
        let states = |d: &pn_model::Document| -> Vec<ProjectRef> { (0..d.history().len()).map(|i| d.state(i).unwrap()).collect() };
        let labels = |d: &pn_model::Document| d.history().iter().map(|h| h.label.clone()).collect::<Vec<_>>();
        // in the next session
        let next = App::new(Engine::new());
        next.engine.doc.open(&file).unwrap();
        let e = &next.engine.doc;
        let opened = e.snapshot();
        assert_eq!(unread(&opened), 10);
        let mut z = Steps::default();
        assert_eq!(z.bring_back(e).unwrap(), 4);
        assert_eq!(unread(&opened), 10, "what came back read none");
        assert_eq!(labels(e), labels(d));
        let back = states(e);
        assert!(back.iter().all(|p| unread(p) >= 9), "the steps have what nobody used as the film has it: {:?}", back.iter().map(|p| unread(p)).collect::<Vec<_>>());
        for (i, (a, b)) in back.iter().zip(states(d)).enumerate() {
            let mut a = (**a).clone();
            (a.path, a.name) = (b.path.clone(), b.name.clone());
            assert_eq!(a, *b, "state {i}");
        }
        // and it goes on from there, with one line a step
        let n = || std::fs::read_to_string(file_of(&e.snapshot())).unwrap().lines().count();
        z.write(e).unwrap();
        let was = n();
        next.call(&Ctx { actor: "person", ..Ctx::none() }, "marker", json!({"op": "add", "at": "4", "name": "p"})).unwrap();
        z.write(e).unwrap();
        assert!(n() - was <= 2, "{was} lines, then {}", n());
        let _ = std::fs::remove_file(file_of(&e.snapshot()));
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn steps_survive_a_restart() {
        let dir = std::env::temp_dir().join(format!("pounce-steps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("A.pounce");
        let app = App::new(Engine::new());
        let c = |app: &App, t: &str, a: Value| app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, t, a).unwrap().json;
        c(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25"}));
        let mut s = Steps::default();
        for i in 0..4 {
            c(
                &app,
                "place",
                json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append", "label": format!("Clip {i}")}),
            );
            s.write(&app.engine.doc).unwrap();
        }
        // undone steps stay available, replaced ones do not
        c(&app, "history", json!({"op": "undo", "count": 2}));
        s.write(&app.engine.doc).unwrap();
        c(&app, "marker", json!({"op": "add", "at": "1", "name": "m", "label": "Mark"}));
        s.write(&app.engine.doc).unwrap();
        c(&app, "history", json!({"op": "undo"}));
        app.engine.doc.save(Some(&file)).unwrap();
        s.write(&app.engine.doc).unwrap();
        let states: Vec<_> = (0..app.engine.doc.history().len()).map(|i| app.engine.doc.state(i).unwrap()).collect();
        let names = |a: &App| a.engine.doc.history().iter().map(|h| h.label.clone()).collect::<Vec<_>>();
        let before = names(&app);

        let other = App::new(Engine::new());
        other.engine.doc.open(&file).unwrap();
        let mut t = Steps::default();
        assert_eq!(t.bring_back(&other.engine.doc).unwrap(), 3);
        assert_eq!(names(&other), before);
        assert!(other.engine.doc.can_undo() && other.engine.doc.can_redo() && !other.engine.doc.dirty());
        for (i, p) in states.iter().enumerate() {
            let mut a = (*other.engine.doc.state(i).unwrap()).clone();
            (a.path, a.name) = (p.path.clone(), p.name.clone());
            assert_eq!(a, **p, "state {i}");
        }
        // what did not change is one object
        let seq = |i: usize| other.engine.doc.state(i).unwrap().active().unwrap().video[0].clips[0].clone();
        assert!(Arc::ptr_eq(&seq(2), &seq(3)));
        let d = &other.engine.doc;
        assert_eq!(d.undo_label().as_deref(), Some("Clip 1"));
        assert!(d.undo());
        assert_eq!(d.snapshot().active().unwrap().video[0].clips.len(), 1);
        c(&other, "history", json!({"op": "redo", "count": 2}));
        assert_eq!(d.snapshot().active().unwrap().markers.len(), 1);
        // and it goes on from there
        t.write(d).unwrap();
        let n = std::fs::read_to_string(file_of(&d.snapshot())).unwrap().lines().count();
        c(&other, "marker", json!({"op": "add", "at": "2", "name": "n"}));
        t.write(d).unwrap();
        assert_eq!(std::fs::read_to_string(file_of(&d.snapshot())).unwrap().lines().count(), n + 1);
        // opened by somebody else, edited, and only then looked at: the past is there all the same
        d.save(None).unwrap();
        t.write(d).unwrap();
        let third = App::new(Engine::new());
        third.engine.doc.open(&file).unwrap();
        c(&third, "marker", json!({"op": "add", "at": "3", "name": "o"}));
        let mut u = Steps::default();
        u.write(&third.engine.doc).unwrap();
        assert_eq!(third.engine.doc.history().len(), d.history().len() + 1);
        let fourth = App::new(Engine::new());
        third.engine.doc.save(None).unwrap();
        u.write(&third.engine.doc).unwrap();
        fourth.engine.doc.open(&file).unwrap();
        assert_eq!(Steps::default().bring_back(&fourth.engine.doc).unwrap() + 1, third.engine.doc.history().len());
        // another state than any step: no history is invented
        let mut q = (*d.snapshot()).clone();
        q.default_w = 111;
        d.reset(q);
        assert_eq!(Steps::default().bring_back(d).unwrap(), 0);
        let _ = std::fs::remove_file(file_of(&d.snapshot()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
