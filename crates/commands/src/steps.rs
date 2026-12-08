//! The undo history on disk (G-62, 7.6): it outlives the session and a crash. One file per project; every line is a step, stored as what it
//! changed, so a file of 500 steps is hardly larger than the project. A line with a job (`came`) is none: the job came into the queue by no step
//! (`Document::queue_in`), and every step that stands before it has it from there on.
use crate::*;
use pn_model::Project;
use pn_model::doc::Step;
pub(crate) use pn_model::named::{apply, diff};
use pn_model::queue::Came;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Steps that are kept across sessions.
const KEEP: usize = 500;
/// Bytes of states built when a project is opened, and the time that may take.
const ROOM: usize = 96 << 20;
const PATIENCE: Duration = Duration::from_secs(4);

fn file_of(p: &Project) -> PathBuf {
    crate::versions::home(p).join("steps")
}
fn value_of(p: &Project) -> Result<Value> {
    Ok(serde_json::to_value(p)?)
}
/// What a state is recognised by. The name is not part of it: saving gives an untitled project its name.
fn hash_of(v: &Value) -> u64 {
    let Some(o) = v.as_object() else { return 0 };
    let mut h = 0;
    for (k, x) in o.iter().filter(|(k, _)| *k != "name") {
        h = hash64(x.to_string().as_bytes(), hash64(k.as_bytes(), h));
    }
    h
}
/// The project of a state, as this version has it (also one that an older version kept).
fn project_of(v: &Value) -> Result<Project> {
    let mut p: Project = serde_json::from_value(v.clone())?;
    p.minor = p.minor.max(pn_model::FORMAT_MINOR);
    Ok(p)
}
/// Steps that a version before this one kept say the same state in other values (another minor version, something said twice): the last of them, where it
/// is the state `h` as this version says it. So an update leaves what can be undone.
fn of_before(lines: &[Value], h: u64) -> Option<usize> {
    let mut state = lines.first()?.get("full")?.clone();
    for l in &lines[1..] {
        apply(&mut state, &mut l["d"].clone()).ok()?
    }
    let p = project_of(&state).ok()?;
    (hash_of(&value_of(&p).ok()?) == h).then(|| lines.len() - 1)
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
/// Writes the history of one document as it grows. Not for the interface thread: states are serialised.
#[derive(Default)]
pub struct Steps {
    file: PathBuf,
    /// Counts projects (`Document::opened`).
    opened: u64,
    /// Steps in the file, by serial and version: a step whose state was replaced (a drag, a repeated key) is written again.
    serials: Vec<(u64, u64)>,
    /// The state after the last of them.
    last: Value,
    lines: usize,
    /// How many of the jobs that came by no step are in the file (`Document::came`).
    came: usize,
    /// Of projects that are open beside this one.
    beside: std::collections::HashMap<u64, Steps>,
}
impl Steps {
    /// Append what is new; start over when the file does not fit the document.
    pub fn write(&mut self, doc: &pn_model::Document) -> Result<()> {
        let now = doc.snapshot();
        let file = file_of(&now);
        // (the steps of a project that is locked are in no file)
        if now.sealed.is_some() {
            *self = Steps { beside: std::mem::take(&mut self.beside), ..Default::default() };
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        self.follow(doc);
        if self.opened != doc.opened() || self.file.as_os_str().is_empty() {
            // another project was opened, by an agent perhaps
            if let Err(e) = self.bring_back(doc) {
                logd!("steps", "{e:#}");
            }
        } else if self.file != file && file.exists() {
            // saved for the first time: what was kept came along
            self.file = file.clone();
        }
        let came = doc.came();
        // the newest ones: of a long session there are more in memory than are kept across sessions
        let (items, skip) = newest(doc);
        let first = items.first().map(key).unwrap_or_default();
        let at = self.serials.iter().position(|s| *s == first);
        let (Some(at), true) = (at, self.file == file && self.lines < 4 * KEEP) else {
            return self.rewrite(doc, file);
        };
        let same = self.serials[at..].iter().zip(&items).take_while(|(a, b)| **a == key(b)).count();
        let mut out = String::new();
        let new = came.get(self.came..).unwrap_or_default();
        for c in new {
            out += &format!("{}\n", json!({"came": c}));
        }
        (self.came, self.lines) = (came.len(), self.lines + new.len());
        let cut = at + same < self.serials.len();
        if cut {
            // steps that were undone and then replaced, or that went on
            out += &format!("{}\n", json!({"cut": at + same}));
            self.serials.truncate(at + same);
            self.lines += 1;
        }
        if cut || !new.is_empty() {
            let Some(p) = doc.state(skip + same.saturating_sub(1)) else { return self.rewrite(doc, file) };
            self.last = value_of(&p)?;
        }
        for (i, e) in items.iter().enumerate().skip(same) {
            let Some(p) = doc.state(skip + i) else { return self.rewrite(doc, file) };
            let v = value_of(&p)?;
            out += &format!("{}\n", json!({"label": e.label, "actor": e.actor, "at": e.at, "h": hash_of(&v), "d": diff(&self.last, &v)}));
            self.last = v;
            self.serials.push(key(e));
            self.lines += 1;
        }
        if out.is_empty() {
            return Ok(());
        }
        let mut f = std::fs::OpenOptions::new().append(true).open(&file)?;
        f.write_all(out.as_bytes())?;
        Ok(())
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
            beside.insert(was.opened, Steps { last: Value::Null, ..was });
        }
        let open: Vec<u64> = doc.open_projects().into_iter().map(|p| p.id).collect();
        beside.retain(|k, _| open.contains(k));
        if let Some(mut s) = beside.remove(&now) {
            // (what the last step in the file led to; without it the file is written anew)
            let hist = doc.history();
            let last = s.serials.last().and_then(|k| hist.iter().position(|i| key(i) == *k)).and_then(|i| doc.state(i)).and_then(|p| value_of(&p).ok());
            match last {
                Some(v) => s.last = v,
                None => s.serials.clear(),
            }
            *self = s
        }
        self.beside = beside;
    }
    fn rewrite(&mut self, doc: &pn_model::Document, file: PathBuf) -> Result<()> {
        // a state that cannot be read back is no step any more: then once more without it
        let mut r = Ok(());
        for _ in 0..KEEP {
            let n = doc.undo_trouble().lost;
            r = self.rewrite_once(doc, &file);
            if r.is_ok() || doc.undo_trouble().lost == n {
                break;
            }
        }
        r
    }
    fn rewrite_once(&mut self, doc: &pn_model::Document, file: &Path) -> Result<()> {
        *self = Steps { file: file.into(), opened: doc.opened(), came: doc.came().len(), beside: std::mem::take(&mut self.beside), ..Default::default() };
        let (items, skip) = newest(doc);
        let mut out = String::new();
        for (i, e) in items.iter().enumerate() {
            let p = doc.state_at(skip + i)?;
            let v = value_of(&p)?;
            let mut o = json!({"label": e.label, "actor": e.actor, "at": e.at, "h": hash_of(&v)});
            if i == 0 {
                o["full"] = v.clone();
            } else {
                o["d"] = diff(&self.last, &v);
            }
            out += &format!("{o}\n");
            self.last = v;
            self.serials.push(key(e));
            self.lines += 1;
        }
        crate::versions::settle(&doc.snapshot());
        if let Some(d) = file.parent() {
            std::fs::create_dir_all(d)?;
        }
        write_atomic(file, out.as_bytes())
    }
    // -------------------------------------------------------------- reading
    /// The project was opened: put the steps of earlier sessions around its state. Returns how many came back.
    pub fn bring_back(&mut self, doc: &pn_model::Document) -> Result<usize> {
        *self = Steps { opened: doc.opened(), beside: std::mem::take(&mut self.beside), ..Default::default() };
        let Some(first) = doc.history().first().map(|i| i.serial) else { return Ok(0) };
        let p = doc.begun().context("the history changed")?;
        let path = file_of(&p);
        let Ok(text) = std::fs::read_to_string(&path) else { return Ok(0) };
        let mut lines: Vec<Value> = vec![];
        // jobs that came by no step, and how many there were when a line was written
        let (mut came, mut had): (Vec<Came>, Vec<usize>) = (vec![], vec![]);
        let mut count = 0;
        for l in text.lines() {
            // a line that was being written when the process died ends the file
            let Ok(mut v) = serde_json::from_str::<Value>(l) else { break };
            count += 1;
            match v["cut"].as_u64() {
                Some(n) => {
                    lines.truncate(n as usize);
                    had.truncate(n as usize)
                }
                None if v.get("came").is_some() => match serde_json::from_value(v["came"].take()) {
                    Ok(c) => came.push(c),
                    Err(_) => break,
                },
                None => {
                    lines.push(v);
                    had.push(came.len())
                }
            }
        }
        let here = value_of(&p)?;
        let h = hash_of(&here);
        let Some(k) = lines.iter().rposition(|l| l["h"].as_u64() == Some(h)).or_else(|| of_before(&lines, h)) else { return Ok(0) };
        let size = here.to_string().len().max(1);
        let from = k.saturating_sub((ROOM / size).clamp(20, KEEP));
        let t0 = std::time::Instant::now();
        let step = |l: &Value, p: Project| Step {
            p,
            label: l["label"].as_str().unwrap_or("").into(),
            actor: l["actor"].as_str().unwrap_or("").into(),
            at: l["at"].as_u64().unwrap_or(0),
        };
        let mut state = Value::Null;
        let (mut past, mut next): (Vec<Step>, Vec<Step>) = (vec![], vec![]);
        for i in 0..lines.len() {
            let mut d = lines[i]["d"].take();
            if i > 0 {
                with_jobs(&mut state, &came[had[i - 1]..had[i]])?
            }
            if i == 0 {
                state = lines[0]["full"].take();
            } else if apply(&mut state, &mut d).is_err() {
                // damaged: nothing before this can be trusted to lead here
                return Ok(0);
            }
            if i < from || i == k {
                continue;
            }
            if t0.elapsed() > PATIENCE {
                return Ok(0);
            }
            let mut q = project_of(&state)?;
            came[had[i]..].iter().for_each(|c| _ = c.put(&mut q));
            q.path = p.path.clone();
            // what did not change is shared, as it would be without the restart
            let v = if i < k { &mut past } else { &mut next };
            share(&mut q, &p);
            if let Some(l) = v.last() {
                share(&mut q, &l.p);
            }
            v.push(step(&lines[i], q));
        }
        with_jobs(&mut state, &came[had.last().copied().unwrap_or(0)..])?;
        let (n, m) = (past.len(), next.len());
        let own = step(&lines[k], Project::default());
        ensure!(doc.adopt(first, past, own, next), "another project was opened");
        let hist = doc.history();
        // redo steps come back only to a document that was not edited since
        let adopted = if hist.len() == n + 1 + m { n + 1 + m } else { n + 1 };
        let mut serials = vec![(0, 0); from];
        serials.extend(hist.iter().take(adopted).map(key));
        // (jobs have come since it was opened: the line of that state is not how it looks any more)
        if let Some(s) = serials.get_mut(from + n).filter(|_| !doc.came().is_empty()) {
            s.1 = 0
        }
        *self = Steps { file: path.clone(), opened: doc.opened(), serials, last: state, lines: count, came: 0, beside: std::mem::take(&mut self.beside) };
        if adopted < n + 1 + m {
            let mut f = std::fs::OpenOptions::new().append(true).open(&path)?;
            f.write_all(format!("{}\n", json!({"cut": k + 1})).as_bytes())?;
            self.last = here;
            self.lines += 1;
        }
        Ok(n)
    }
}
/// A state with the jobs that came after it.
fn with_jobs(state: &mut Value, came: &[Came]) -> Result<()> {
    if !came.is_empty() {
        let mut p = project_of(state)?;
        came.iter().for_each(|c| _ = c.put(&mut p));
        *state = value_of(&p)?
    }
    Ok(())
}
/// Parts of `a` that equal those of `b` become the same objects.
fn share(a: &mut Project, b: &Project) {
    for (id, m) in &mut a.media {
        if let Some(o) = b.media.get(id).filter(|o| **o == *m) {
            *m = o.clone();
        }
    }
    for (id, s) in &mut a.sequences {
        let Some(o) = b.sequences.get(id) else { continue };
        if **o == **s {
            *s = o.clone();
            continue;
        }
        let s = Arc::make_mut(s);
        for t in s.tracks_mut() {
            let Some(x) = o.track(t.id) else { continue };
            if **x == **t {
                *t = x.clone();
                continue;
            }
            let by_id: std::collections::HashMap<Id, &ClipRef> = x.clips.iter().map(|c| (c.id, c)).collect();
            for c in &mut Arc::make_mut(t).clips {
                if let Some(d) = by_id.get(&c.id).filter(|d| ***d == *c) {
                    *c = (*d).clone();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
