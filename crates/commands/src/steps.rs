//! The undo history on disk (G-62, 7.6): it outlives the session and a crash. One file per project; every line is a step, stored as what it
//! changed, so a file of 500 steps is hardly larger than the project. A line with a job (`came`) is none: the job came into the queue by no step
//! (`Document::queue_in`), and every step that stands before it has it from there on. Each line says by what its state is known (`k`): a state that does not
//! come out as that when it is put together again is none, and nothing that depends on it comes back.
use crate::*;
use pn_model::Project;
use pn_model::doc::Step;
pub(crate) use pn_model::named::{apply, diff};
use pn_model::queue::Came;
use std::collections::{HashMap, HashSet};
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
/// A project without its timelines, and without its media where they are said already.
fn value_of_rest(p: &Project, media: bool) -> Result<Value> {
    let media = if media { p.media.clone() } else { Default::default() };
    Ok(serde_json::to_value(Project { sequences: Default::default(), media, ..p.clone() })?)
}
/// A state and what it is recognised by, part by part: what another state shares with it is the same there (a film of 10,000 clips in 100 timelines has
/// hardly anything else after an edit). A timeline that is not read is none for it (`Timelines::said`).
struct Known {
    p: ProjectRef,
    media: u64,
    timelines: HashMap<Id, u64>,
    all: u64,
}
impl Known {
    fn of(p: ProjectRef, before: Option<&Known>) -> Result<Known> {
        let before = before.filter(|b| b.p.uuid == p.uuid);
        let media = match before.filter(|b| b.p.media.same(&p.media)) {
            Some(b) => b.media,
            None => hash64(&serde_json::to_vec(&p.media)?, 0),
        };
        let said = |id: &Id| before.filter(|b| b.p.sequences.same(id, &p.sequences)).and_then(|b| b.timelines.get(id).copied()).or_else(|| p.sequences.said(id)).unwrap_or(0);
        let timelines: HashMap<Id, u64> = p.sequences.all_keys().map(|id| (*id, said(id))).collect();
        // (the name is not part of it: saving gives an untitled project its name)
        let rest = value_of_rest(&p, false)?;
        let mut all = hash64(&media.to_le_bytes(), 0);
        for (k, x) in rest.as_object().into_iter().flatten().filter(|(k, _)| !matches!(k.as_str(), "name" | "media" | "sequences")) {
            all = hash64(x.to_string().as_bytes(), hash64(k.as_bytes(), all));
        }
        for id in p.sequences.all_keys() {
            all = hash64(&timelines[id].to_le_bytes(), hash64(&id.to_le_bytes(), all))
        }
        Ok(Known { p, media, timelines, all })
    }
}
/// What turns one state into the next (`named::diff` of them as values): only what they do not share is made a value for it.
fn between(a: &Project, b: &Project) -> Result<Value> {
    let media = !a.media.same(&b.media);
    let mut d = match diff(&value_of_rest(a, media)?, &value_of_rest(b, media)?) {
        Value::Null => json!({"o": {}, "x": []}),
        d => d,
    };
    let value = |p: &Project, id: &Id| -> Result<Value> { Ok(p.sequences.apart(id, |s| serde_json::to_value(s)).context("timeline")??) };
    let mut o = serde_json::Map::new();
    for id in b.sequences.all_keys().filter(|id| !a.sequences.same(id, &b.sequences)) {
        let x = match a.sequences.contains_key(id) {
            true => diff(&value(a, id)?, &value(b, id)?),
            false => json!({"r": value(b, id)?}),
        };
        if !x.is_null() {
            o.insert(id.to_string(), x);
        }
    }
    let gone: Vec<String> = a.sequences.all_keys().filter(|id| !b.sequences.contains_key(id)).map(Id::to_string).collect();
    if !(o.is_empty() && gone.is_empty()) {
        d["o"]["sequences"] = json!({"o": o, "x": gone})
    }
    let nothing = d["o"].as_object().is_some_and(|o| o.is_empty()) && d["x"].as_array().is_some_and(|x| x.is_empty());
    Ok(if nothing { Value::Null } else { d })
}
/// A line with a whole state (`full`): its timelines are written one after the other, those that are not read of what is read apart.
fn line_of(mut o: Value, p: &Project) -> Result<String> {
    let hole = new_uuid();
    o["full"] = value_of_rest(p, true)?;
    o["full"]["sequences"] = json!(hole);
    let line = o.to_string();
    let (head, tail) = line.split_once(&format!("\"{hole}\"")).context("no place for the timelines")?;
    let mut out = format!("{head}{{");
    for (i, id) in p.sequences.all_keys().enumerate() {
        let one = p.sequences.apart(id, |s| serde_json::to_string(s)).context("timeline")??;
        out += &format!("{}\"{id}\":{one}", if i > 0 { "," } else { "" });
    }
    Ok(out + "}" + tail)
}
/// The project of a state, as this version has it (also one that an older version kept).
fn project_of(v: &Value) -> Result<Project> {
    let mut p: Project = serde_json::from_value(v.clone())?;
    p.minor = p.minor.max(pn_model::FORMAT_MINOR);
    Ok(p)
}
/// What versions up to 0.18.0 know a state by (`h` of their lines): all of it as values.
fn known_before(p: &Project) -> Result<u64> {
    let v = serde_json::to_value(Project { sequences: p.sequences.detached(), ..p.clone() })?;
    let said = v.as_object().into_iter().flatten().filter(|(k, _)| *k != "name");
    Ok(said.fold(0, |h, (k, x)| hash64(x.to_string().as_bytes(), hash64(k.as_bytes(), h))))
}
/// Steps that a version before this one kept say the same state in other values (another minor version, something said twice): the last of them, where it
/// is the state `h` as this version says it. So an update leaves what can be undone.
fn of_before(lines: &[Value], h: u64) -> Option<usize> {
    let mut state = lines.first()?.get("full")?.clone();
    for l in &lines[1..] {
        apply(&mut state, &mut l["d"].clone()).ok()?
    }
    let p = project_of(&state).ok()?;
    (known_before(&p).ok()? == h).then(|| lines.len() - 1)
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
    /// The state after the last of them; None: of one that is open beside.
    last: Option<Known>,
    lines: usize,
    /// How many of the jobs that came by no step are in the file (`Document::came`).
    came: usize,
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
            self.last = Some(Known::of(p, self.last.as_ref())?);
        }
        for (i, e) in items.iter().enumerate().skip(same) {
            let Some(p) = doc.state(skip + i) else { return self.rewrite(doc, file) };
            let Some(last) = self.last.take() else { return self.rewrite(doc, file) };
            let d = between(&last.p, &p)?;
            let k = Known::of(p, Some(&last))?;
            out += &format!("{}\n", json!({"label": e.label, "actor": e.actor, "at": e.at, "k": k.all, "d": d}));
            self.last = Some(k);
            self.serials.push(key(e));
            self.lines += 1;
        }
        if out.is_empty() {
            return Ok(());
        }
        // (what could not be written is in no line: the next one does not go on from it, and all is written anew)
        pn_base::output::append_own(&file, out.as_bytes()).inspect_err(|_| self.serials.clear())?;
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
            beside.insert(was.opened, Steps { last: None, ..was });
        }
        let open: Vec<u64> = doc.open_projects().into_iter().map(|p| p.id).collect();
        beside.retain(|k, _| open.contains(k));
        if let Some(mut s) = beside.remove(&now) {
            // (what the last step in the file led to; without it the file is written anew)
            let hist = doc.history();
            let last = s.serials.last().and_then(|k| hist.iter().position(|i| key(i) == *k)).and_then(|i| doc.state(i)).and_then(|p| Known::of(p, None).ok());
            match last {
                Some(k) => s.last = Some(k),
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
        if r.is_err() {
            // (what is not in the file is not counted as written)
            self.serials.clear()
        }
        r
    }
    fn rewrite_once(&mut self, doc: &pn_model::Document, file: &Path) -> Result<()> {
        *self = Steps { file: file.into(), opened: doc.opened(), came: doc.came().len(), beside: std::mem::take(&mut self.beside), ..Default::default() };
        let (items, skip) = newest(doc);
        let mut out = String::new();
        for (i, e) in items.iter().enumerate() {
            let p = doc.state_at(skip + i)?;
            let k = Known::of(p, self.last.as_ref())?;
            let mut o = json!({"label": e.label, "actor": e.actor, "at": e.at, "k": k.all});
            out += &match &self.last {
                None => line_of(o, &k.p)?,
                Some(last) => {
                    o["d"] = between(&last.p, &k.p)?;
                    o.to_string()
                }
            };
            out.push('\n');
            self.last = Some(k);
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
        let (mut count, mut size) = (0, 1);
        // a line that was being written when the process died ends the file (which is written anew with the next step: nothing is put behind it)
        let mut whole_file = text.ends_with('\n');
        for l in text.lines() {
            let Ok(mut v) = serde_json::from_str::<Value>(l) else {
                whole_file = false;
                break;
            };
            count += 1;
            match v["cut"].as_u64() {
                Some(n) => {
                    lines.truncate(n as usize);
                    had.truncate(n as usize)
                }
                None if v.get("came").is_some() => match serde_json::from_value(v["came"].take()) {
                    Ok(c) => came.push(c),
                    Err(_) => {
                        whole_file = false;
                        break;
                    }
                },
                None => {
                    if lines.is_empty() {
                        size = l.len().max(1)
                    }
                    lines.push(v);
                    had.push(came.len())
                }
            }
        }
        let here = Known::of(p.clone(), None)?;
        let of_this = lines.iter().rposition(|l| l["k"].as_u64() == Some(here.all));
        // (lines of a version before are known by what that one knew them by: the file is written anew with the next step)
        let before = || -> Option<usize> {
            let h = lines.iter().any(|l| l["h"].is_u64()).then(|| known_before(&p).ok())??;
            lines.iter().rposition(|l| l["h"].as_u64() == Some(h)).or_else(|| of_before(&lines, h))
        };
        let Some(k) = of_this.or_else(before) else { return Ok(0) };
        whole_file &= of_this.is_some();
        let from = k.saturating_sub((ROOM / size).clamp(20, KEEP));
        let t0 = std::time::Instant::now();
        let step = |l: &Value, p: Project| Step {
            p,
            label: l["label"].as_str().unwrap_or("").into(),
            actor: l["actor"].as_str().unwrap_or("").into(),
            at: l["at"].as_u64().unwrap_or(0),
        };
        let mut state = Value::Null;
        // timelines that no step touched are those of the film that is open (one of the states is that film): they are not made of values, nor read
        let still = untouched(&lines, &p);
        let whole = |state: &Value| -> Result<Project> {
            let mut q = project_of(state)?;
            still.iter().for_each(|id| q.sequences.put_as(id, &p.sequences));
            Ok(q)
        };
        let (mut past, mut next): (Vec<Step>, Vec<Step>) = (vec![], vec![]);
        // what the last state was known by that was put together
        let mut known: Option<Known> = None;
        let mut all = lines.len();
        for i in 0..lines.len() {
            let mut d = lines[i]["d"].take();
            if i > 0 {
                with_jobs(&mut state, &came[had[i - 1]..had[i]], &whole)?
            }
            if i == 0 {
                state = lines[0]["full"].take();
                if let Some(s) = state["sequences"].as_object_mut() {
                    still.iter().for_each(|id| _ = s.shift_remove(&id.to_string()))
                }
            } else if apply(&mut state, &mut d).is_err() {
                // damaged: nothing before this can be trusted to lead here, nothing after it comes of it
                if i > k {
                    all = i;
                    break;
                }
                return Ok(0);
            }
            if i < from || i == k {
                continue;
            }
            if t0.elapsed() > PATIENCE {
                return Ok(0);
            }
            let mut q = whole(&state)?;
            q.path = p.path.clone();
            // what did not change is shared, as it would be without the restart
            let v = if i < k { &mut past } else { &mut next };
            share(&mut q, &p, Some(&here));
            if let Some(l) = v.last() {
                share(&mut q, &l.p, None);
            }
            // (a line that is whole and says something else than was written, or one that is missing: the film would be one that never was)
            if let Some(want) = lines[i]["k"].as_u64() {
                let is = Known::of(Arc::new(q), Some(known.as_ref().unwrap_or(&here)))?;
                if is.all != want {
                    if i > k {
                        all = i;
                        break;
                    }
                    return Ok(0);
                }
                q = (*is.p).clone();
                known = Some(is);
            }
            // (jobs that came by no step after it was written)
            came[had[i]..].iter().for_each(|c| _ = c.put(&mut q));
            v.push(step(&lines[i], q));
        }
        whole_file &= all == lines.len();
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
        // (a file that is not all of it as it was written is written anew)
        let count = if whole_file { count } else { 4 * KEEP };
        // (what the last line leads to: the last step that was undone, else the state that is open)
        let last = match adopted < n + 1 + m || m == 0 {
            true => here,
            false => Known::of(doc.state(adopted - 1).context("the history changed")?, Some(&here))?,
        };
        *self = Steps { file: path.clone(), opened: doc.opened(), serials, last: Some(last), lines: count, came: 0, beside: std::mem::take(&mut self.beside) };
        if adopted < n + 1 + m && whole_file {
            pn_base::output::append_own(&path, format!("{}\n", json!({"cut": k + 1})).as_bytes()).inspect_err(|_| self.serials.clear())?;
            self.lines += 1;
        }
        Ok(n)
    }
}
/// The timelines of the film that no line changes, adds or takes away, and that its first state has: they are the same in every state. None where a line is of
/// another form.
fn untouched(lines: &[Value], p: &Project) -> Vec<Id> {
    let Some(first) = lines.first().and_then(|l| l["full"]["sequences"].as_object()) else { return vec![] };
    let mut touched: HashSet<&str> = HashSet::new();
    for d in lines[1..].iter().map(|l| &l["d"]).filter(|d| !d.is_null()) {
        let Some(o) = d["o"].as_object() else { return vec![] };
        let Some(s) = o.get("sequences") else { continue };
        let (Some(o), Some(x)) = (s["o"].as_object(), s["x"].as_array()) else { return vec![] };
        touched.extend(o.keys().map(String::as_str).chain(x.iter().filter_map(Value::as_str)));
    }
    p.sequences.all_keys().copied().filter(|id| { let id = id.to_string(); first.contains_key(&id) && !touched.contains(&*id) }).collect()
}
/// A state with the jobs that came after it.
fn with_jobs(state: &mut Value, came: &[Came], whole: &dyn Fn(&Value) -> Result<Project>) -> Result<()> {
    if !came.is_empty() {
        let mut p = whole(state)?;
        came.iter().for_each(|c| _ = c.put(&mut p));
        // (a job changes nothing of media and timelines)
        let mut v = value_of_rest(&p, false)?;
        (v["media"], v["sequences"]) = (state["media"].take(), state["sequences"].take());
        *state = v
    }
    Ok(())
}
/// Parts of `a` that equal those of `b` become the same objects. `known`: of `b`, whose timelines are not all read; none is read for it.
fn share(a: &mut Project, b: &Project, known: Option<&Known>) {
    for (id, m) in &mut a.media {
        if let Some(o) = b.media.get(id).filter(|o| **o == *m) {
            *m = o.clone();
        }
    }
    if a.media.len() == b.media.len() && a.media.values().zip(b.media.values()).all(|(x, y)| Arc::ptr_eq(x, y)) {
        a.media = b.media.clone()
    }
    let ids: Vec<Id> = a.sequences.all_keys().copied().filter(|id| b.sequences.contains_key(id) && !a.sequences.same(id, &b.sequences)).collect();
    for id in ids {
        if !b.sequences.is_read(&id) {
            if known.and_then(|k| k.timelines.get(&id).copied()).is_some_and(|h| a.sequences.said(&id) == Some(h)) {
                a.sequences.put_as(&id, &b.sequences)
            }
            continue;
        }
        // (neither is read for it: both are)
        let (Some(o), true) = (b.sequences.get(&id), a.sequences.is_read(&id)) else { continue };
        let Some(s) = a.sequences.get_mut(&id) else { continue };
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
            let by_id: HashMap<Id, &ClipRef> = x.clips.iter().map(|c| (c.id, c)).collect();
            for c in &mut Arc::make_mut(t).clips {
                if let Some(d) = by_id.get(&c.id).filter(|d| ***d == *c) {
                    *c = (*d).clone();
                }
            }
        }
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
