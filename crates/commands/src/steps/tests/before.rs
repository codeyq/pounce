//! The record of steps as Pounce 0.18.0 writes and reads it (`steps.rs` of the tag v0.18.0, without its tests), for the tests that hold the one of now against
//! it. Nothing of it is changed but the name of its file, which a test chooses, so that both can write of one film at the same time.
thread_local! {
    pub(super) static NAME: std::cell::Cell<&'static str> = const { std::cell::Cell::new("steps") };
}
// The undo history on disk (G-62, 7.6): it outlives the session and a crash. One file per project; every line is a step, stored as what it
// changed, so a file of 500 steps is hardly larger than the project. A line with a job (`came`) is none: the job came into the queue by no step
// (`Document::queue_in`), and every step that stands before it has it from there on.
use crate::*;
use pn_model::Project;
use pn_model::doc::Step;
use pn_model::named::{apply, diff};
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
    crate::versions::home(p).join(NAME.get())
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
