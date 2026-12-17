//! Steps of earlier sessions are put together again, one line after the other. Each state is asked by itself whether it is what its line says: one that is not is none of the steps, and
//! those that are right stay, before it and behind it. Where the lines lead nowhere any more they are gone on with from the film that is open, if that is one of their states.
use super::kept::{Kept, Left, Line, Mark};
use super::known::{APART, Known, value_of_rest};
use super::*;
use pn_model::states::NamedState;
use pn_model::{MediaItem, Sequence, Snapshot};
use serde::Deserialize;
use std::collections::BTreeSet;
use std::time::Instant;

/// So many steps come back in any case, also where the machine is slow.
const FEW: usize = 20;
/// How long the line of a film is looked for that says something else than it.
const GLANCE: Duration = Duration::from_millis(300);

/// What the lines lead to, one after the other: as values, and as the project that they are. Of each line only what it changes is made anew.
pub(super) struct Chain<'a> {
    /// The state that some line leads to: what is the same there is the same object here, and is not made again.
    film: &'a Known,
    /// Media and timelines that no line changes and that are the film's (it is one of the states).
    still: Still,
    /// None: the lines lead nowhere.
    v: Option<Value>,
    states: Vec<Snapshot>,
    /// Those of the line before.
    pub were: Vec<Snapshot>,
    known: Option<Known>,
    /// What has changed since `known` was made. None: anything.
    media: Option<BTreeSet<Id>>,
    timelines: Option<BTreeSet<Id>>,
    stale: bool,
}
#[derive(Default)]
struct Still {
    media: BTreeSet<Id>,
    timelines: BTreeSet<Id>,
}
/// The numbers of the parts of `k` that a difference changes; None: it can be any.
fn touched(d: &Value, k: &str) -> Option<BTreeSet<Id>> {
    let Some(x) = d["o"].get(k) else { return Some(BTreeSet::new()) };
    let (o, gone) = (x["o"].as_object()?, x["x"].as_array()?);
    o.keys().map(String::as_str).chain(gone.iter().filter_map(Value::as_str)).map(|id| id.parse().ok()).collect()
}
impl Still {
    /// Of lines that can all be read, whose first one is a whole state.
    fn of(lines: &[Line], p: &Project) -> Still {
        let find = |k: &str, all: &mut dyn Iterator<Item = Id>| -> BTreeSet<Id> {
            let Some(first) = lines.first().and_then(|l| l.v["full"][k].as_object()) else { return BTreeSet::new() };
            let mut any = BTreeSet::new();
            for l in &lines[1..] {
                let d = &l.v["d"];
                if l.v.is_null() || !(d.is_null() || d["o"].is_object()) {
                    return BTreeSet::new();
                }
                match touched(d, k) {
                    Some(t) => any.extend(t),
                    None => return BTreeSet::new(),
                }
            }
            all.filter(|id| !any.contains(id) && first.contains_key(&id.to_string())).collect()
        };
        Still { media: find("media", &mut p.media.keys().copied()), timelines: find("sequences", &mut p.sequences.all_keys().copied()) }
    }
}
fn states_apply(l: &mut Vec<Snapshot>, mut d: Value) -> Result<()> {
    let Some(o) = d.as_object_mut() else { return Ok(()) };
    if let Some(r) = o.remove("r") {
        *l = serde_json::from_value(r)?
    } else if let Some(s) = o.get_mut("s") {
        let (at, n) = (s[0].as_u64().context("no index")? as usize, s[1].as_u64().context("no count")? as usize);
        ensure!(at.checked_add(n).is_some_and(|e| e <= l.len()), "splice out of range");
        let new: Vec<Snapshot> = serde_json::from_value(s[2].take())?;
        l.splice(at..at + n, new);
    } else if let Some(Value::Array(a)) = o.get_mut("a") {
        for x in a {
            let s = l.get_mut(x[0].as_u64().context("no index")? as usize).context("index out of range")?;
            let mut d = x[1].take();
            let state = d.get_mut("o").and_then(Value::as_object_mut).and_then(|o| o.remove("state"));
            let was = s.state.clone();
            let mut v = serde_json::to_value(Snapshot { state: NamedState::default(), ..s.clone() })?;
            apply(&mut v, &mut d)?;
            *s = serde_json::from_value(v)?;
            s.state = match state {
                None => was,
                Some(mut d) => {
                    let mut v = Value::clone(&was);
                    apply(&mut v, &mut d)?;
                    v.into()
                }
            }
        }
    } else {
        bail!("not a difference of states")
    }
    Ok(())
}
impl<'a> Chain<'a> {
    fn new(film: &'a Known, still: Still) -> Chain<'a> {
        Chain { film, still, v: None, states: vec![], were: vec![], known: None, media: None, timelines: None, stale: true }
    }
    fn begins(&mut self, mut v: Value) -> Result<()> {
        let o = v.as_object_mut().context("no state")?;
        let states = o.remove("snapshots");
        self.states = states.map(serde_json::from_value).transpose()?.unwrap_or_default();
        // (the film's are the same object: they may be large)
        for s in &mut self.states {
            if let Some(o) = self.film.p.snapshots.iter().find(|o| *o == s) {
                *s = o.clone()
            }
        }
        for (k, l) in [("media", &self.still.media), ("sequences", &self.still.timelines)] {
            if let Some(o) = o.get_mut(k).and_then(Value::as_object_mut) {
                o.retain(|id, _| id.parse().is_ok_and(|id| !l.contains(&id)))
            }
        }
        (self.v, self.known, self.media, self.timelines, self.stale) = (Some(v), None, None, None, true);
        Ok(())
    }
    /// They lead nowhere from here on.
    fn lost(&mut self) {
        (self.v, self.known) = (None, None)
    }
    /// They go on from the film: it is this state.
    fn from_film(&mut self) -> Result<()> {
        let p = &self.film.p;
        let mut v = value_of_rest(p, true, false)?;
        let each = |id: &Id| -> Result<(String, Value)> { Ok((id.to_string(), p.sequences.apart(id, |s| serde_json::to_value(s)).context("timeline")??)) };
        v["sequences"] = Value::Object(p.sequences.all_keys().filter(|id| !self.still.timelines.contains(id)).map(each).collect::<Result<_>>()?);
        self.begins(v)?;
        self.states = p.snapshots.clone();
        Ok(())
    }
    /// The next line: what its state is that it goes on from, the jobs that had come by then, what it changes.
    fn goes_on(&mut self, jobs: &[Came], line: &mut Value) -> Result<()> {
        ensure!(line.is_object(), "a line that cannot be read");
        if !jobs.is_empty() {
            let mut p = Project::clone(&self.typed()?.p);
            jobs.iter().for_each(|c| _ = c.put(&mut p));
            // (a job changes nothing of media, timelines and states)
            let mut new = value_of_rest(&p, false, false)?;
            let v = self.v.as_mut().context("the lines lead nowhere")?;
            (new["media"], new["sequences"]) = (v["media"].take(), v["sequences"].take());
            (*v, self.stale) = (new, true)
        }
        if let Some(is) = line.get_mut("is").map(Value::take) {
            self.says(is)?
        }
        self.were = self.states.clone();
        let mut d = line["d"].take();
        if d.is_null() {
            return Ok(());
        }
        let v = self.v.as_mut().context("the lines lead nowhere")?;
        ensure!(d["o"].is_object(), "not a difference of states");
        self.media = self.media.take().zip(touched(&d, "media")).map(|(a, b)| &a | &b);
        self.timelines = self.timelines.take().zip(touched(&d, "sequences")).map(|(a, b)| &a | &b);
        if let Some(s) = d["o"].as_object_mut().and_then(|o| o.shift_remove("snapshots")) {
            states_apply(&mut self.states, s)?
        }
        if d["x"].as_array().is_some_and(|x| x.iter().any(|k| k == "snapshots")) {
            self.states.clear()
        }
        self.stale = true;
        apply(v, &mut d)
    }
    /// What is said apart of the state that the next line goes on from.
    fn says(&mut self, mut is: Value) -> Result<()> {
        let v = self.v.as_mut().and_then(Value::as_object_mut).context("the lines lead nowhere")?;
        for k in APART {
            match is.get_mut(k) {
                Some(x) => _ = v.insert(k.into(), x.take()),
                None => _ = v.shift_remove(k),
            }
        }
        self.stale = true;
        Ok(())
    }
    /// The state that they lead to as a project, and what it is known by.
    pub fn typed(&mut self) -> Result<&Known> {
        if self.stale || self.known.is_none() {
            let k = self.make()?;
            (self.known, self.media, self.timelines, self.stale) = (Some(k), Some(BTreeSet::new()), Some(BTreeSet::new()), false)
        }
        self.known.as_ref().context("the lines lead nowhere")
    }
    fn make(&mut self) -> Result<Known> {
        let v = self.v.as_mut().context("the lines lead nowhere")?;
        let o = v.as_object_mut().context("no state")?;
        let (m, s) = (o.swap_remove("media"), o.swap_remove("sequences"));
        let rest = Project::deserialize(&*v);
        let none = serde_json::Map::new();
        let made = (|| -> Result<Project> {
            let mut q = rest?;
            q.minor = q.minor.max(pn_model::FORMAT_MINOR);
            q.path = self.film.p.path.clone();
            let before = self.known.as_ref();
            // (what is the same as in the state before is the same object)
            let near = before.map_or(&self.film.p, |b| &b.p);
            for (id, c) in &mut q.comps {
                if let Some(o) = near.comps.get(id).filter(|o| **o == *c) {
                    *c = o.clone()
                }
            }
            if q.story == near.story {
                q.story = near.story.clone()
            }
            if q.scores == near.scores {
                q.scores = near.scores.clone()
            }
            let (m, s) = (m.as_ref().and_then(Value::as_object).unwrap_or(&none), s.as_ref().and_then(Value::as_object).unwrap_or(&none));
            // media
            let ids: Vec<Id> = match (before, &self.media) {
                (Some(b), Some(t)) => {
                    q.media = b.p.media.clone();
                    t.iter().copied().collect()
                }
                _ => {
                    let film = &self.film.p.media;
                    if self.still.media.len() == film.len() { q.media = film.clone() } else { self.still.media.iter().filter_map(|id| Some((*id, film.get(id)?.clone()))).for_each(|(id, m)| _ = q.media.insert(id, m)) }
                    m.keys().filter_map(|id| id.parse().ok()).collect()
                }
            };
            for id in ids {
                let Some(x) = m.get(&id.to_string()) else {
                    q.media.remove(&id);
                    continue;
                };
                let x = MediaItem::deserialize(x)?;
                let there = [before.map(|b| &b.p), Some(&self.film.p)].into_iter().flatten().find_map(|p| p.media.get(&id).filter(|o| ***o == x));
                let x = there.cloned().unwrap_or_else(|| Arc::new(x));
                q.media.insert(id, x);
            }
            if q.media.len() == self.film.p.media.len() && q.media.values().zip(self.film.p.media.values()).all(|(x, y)| Arc::ptr_eq(x, y)) {
                q.media = self.film.p.media.clone()
            }
            // timelines
            let ids: Vec<Id> = match (before, &self.timelines) {
                (Some(b), Some(t)) => {
                    q.sequences = b.p.sequences.clone();
                    t.iter().copied().collect()
                }
                _ => {
                    self.still.timelines.iter().for_each(|id| q.sequences.put_as(id, &self.film.p.sequences));
                    s.keys().filter_map(|id| id.parse().ok()).collect()
                }
            };
            for id in ids {
                match s.get(&id.to_string()) {
                    Some(x) => _ = q.sequences.insert(id, Arc::new(Sequence::deserialize(x)?)),
                    None => _ = q.sequences.remove(&id),
                }
                share(&mut q, &self.film.p, &id, Some(self.film));
                if let Some(b) = before {
                    share(&mut q, &b.p, &id, None)
                }
            }
            q.snapshots = self.states.clone();
            Ok(q)
        })();
        let o = v.as_object_mut().context("no state")?;
        for (k, x) in [("media", m), ("sequences", s)] {
            o.insert(k.into(), x.unwrap_or_else(|| json!({})));
        }
        Known::of(Arc::new(made?), Some(self.known.as_ref().unwrap_or(self.film)))
    }
    /// What changed where it stands was this (`older`): the number of the film, the timeline that was looked at, its states.
    pub fn put(&mut self, uuid: &str, looked: Id, states: Option<Vec<Snapshot>>) -> Result<()> {
        let v = self.v.as_mut().context("the lines lead nowhere")?;
        (v["uuid"], v["active_sequence"], self.stale) = (json!(uuid), json!(looked), true);
        if let Some(l) = states {
            self.states = l
        }
        self.typed().map(drop)
    }
}
/// What of a timeline equals that of `b` becomes the same objects. `known`: of `b`, whose timelines are not all read; none is read for it.
fn share(a: &mut Project, b: &Project, id: &Id, known: Option<&Known>) {
    if !a.sequences.contains_key(id) || !b.sequences.contains_key(id) || a.sequences.same(id, &b.sequences) {
        return;
    }
    if !b.sequences.is_read(id) {
        if known.and_then(|k| k.timelines.get(id).copied()).is_some_and(|h| a.sequences.said(id) == Some(h)) {
            a.sequences.put_as(id, &b.sequences)
        }
        return;
    }
    // (neither is read for it: both are)
    let (Some(o), true) = (b.sequences.get(id), a.sequences.is_read(id)) else { return };
    let Some(s) = a.sequences.get_mut(id) else { return };
    if **o == **s {
        *s = o.clone();
        return;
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
/// What a step is besides its state.
#[derive(Clone, Default)]
pub(super) struct Said {
    label: String,
    actor: String,
    at: u64,
}
impl Said {
    fn of(v: &Value) -> Said {
        let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Said { label: text("label"), actor: text("actor"), at: v["at"].as_u64().unwrap_or(0) }
    }
    pub fn step(self, p: Project) -> Step {
        Step { p, label: self.label, actor: self.actor, at: self.at }
    }
}
/// The line of the state that `want` is. None: it is none of them, as far as this can tell. `damaged`: the very line may be.
fn place(k: &Kept, want: &Known, damaged: bool, mut end: Instant) -> Option<usize> {
    let is = |l: &Line| l.mark() == Mark::Is(want.all);
    let looked = |l: &Line| l.v["on"].as_u64() == Some(want.p.active_sequence);
    let at = k.lines.iter().rposition(|l| is(l) && looked(l)).or_else(|| k.lines.iter().rposition(is));
    if at.is_some() {
        return at;
    }
    // lines of a version before: as that one knew it
    if k.lines.iter().any(|l| matches!(l.mark(), Mark::Text(_)))
        && let Ok(t) = older::Texts::default().of(want)
        && let Some(at) = k.lines.iter().rposition(|l| l.mark() == Mark::Text(t))
    {
        return Some(at);
    }
    if k.lines.iter().any(|l| l.v["h"].is_u64())
        && let Ok(h) = older::known_before(&want.p)
        && let Some(at) = k.lines.iter().rposition(|l| l.v["h"].as_u64() == Some(h))
    {
        return Some(at);
    }
    // else by what they lead to. Where the first one says what this version says of its state, the others would too, and the film was edited elsewhere (or its line is damaged: a short look)
    let mut first = Chain::new(want, Still::default());
    let told = first.begins(k.lines[0].v["full"].clone()).and_then(|_| first.typed().map(|x| (x.all, older::Texts::default().of(x).ok())));
    if told.is_ok_and(|(all, text)| match k.lines[0].mark() {
        Mark::Is(v) => v == all,
        Mark::Text(t) => Some(t) == text,
        Mark::Unsaid => false,
    }) {
        if !damaged {
            return None;
        }
        end = end.min(Instant::now() + GLANCE)
    }
    // (most films were saved where their history ends)
    let last = k.lines.len() - 1;
    for only in [Some(last), None] {
        let (mut chain, mut found, mut had) = (Chain::new(want, Still::default()), None, 0);
        for (i, l) in k.lines.iter().enumerate() {
            if Instant::now() > end {
                return None;
            }
            let (mut v, jobs) = (l.v.clone(), &k.came[had..l.had]);
            had = l.had;
            if (if i == 0 { chain.begins(v["full"].take()) } else { chain.goes_on(jobs, &mut v) }).is_err() {
                chain.lost()
            }
            if only.is_none_or(|n| n == i)
                && let Ok(x) = chain.typed()
                && x.all == want.all
            {
                found = Some(i)
            }
        }
        if found.is_some() {
            return found;
        }
    }
    None
}
/// The steps around one state of a history.
struct Around {
    past: Vec<Step>,
    own: Said,
    next: Vec<Step>,
    /// The first of all, where it is there and is right: what was before it may be in another file.
    first: Option<Known>,
    /// Which line each of the steps is, before and behind (`Steps::written`), and what each line is known by.
    from: usize,
    marks: Vec<u64>,
    /// Every line is what this version would write, and is here or lies before `from`.
    whole: bool,
    /// Steps of it have not come.
    lacks: bool,
}
/// Puts them together. `later`: those behind it too. None: it takes too long.
fn around(k: &mut Kept, at: usize, want: &Known, later: bool, end: Instant) -> Option<Around> {
    let n = if later { k.lines.len() } else { at + 1 };
    let from = at.saturating_sub(KEEP);
    let half = Instant::now() + end.saturating_duration_since(Instant::now()) / 2;
    let mut o = Around { past: vec![], own: Said::of(&k.lines[at].v), next: vec![], first: None, from, marks: vec![], whole: k.whole, lacks: from > 0 };
    let mut texts = older::Texts::new(&k.lines, &want.p);
    let mut chain = Chain::new(want, Still::of(&k.lines, &want.p));
    let film = &want.p;
    let (mut had, mut strict) = (0, true);
    for i in 0..n {
        if Instant::now() > end {
            return None;
        }
        let mut l = std::mem::take(&mut k.lines[i]);
        let (mark, said, now, jobs) = (l.mark(), Said::of(&l.v), l.of_now(), &k.came[had..l.had]);
        had = l.had;
        o.marks.push(if let Mark::Is(v) = mark { v } else { 0 });
        o.whole &= matches!(mark, Mark::Is(_));
        let led = if i == 0 { chain.begins(l.v["full"].take()) } else { chain.goes_on(jobs, &mut l.v) };
        if led.is_err() {
            chain.lost()
        }
        // (half of the time is over: the newest ones, then, and what is before them stays in the file)
        if i < at && at - i > FEW && o.from < at - FEW && Instant::now() > half {
            o.past.clear();
            (o.from, o.first, o.lacks) = (at - FEW, None, true)
        }
        // (the first one says whether this version knows states as the one that wrote them; what is before `from` is not looked at)
        if i > 0 && i < o.from {
            continue;
        }
        let right = match (chain.typed().map(|x| x.all), mark) {
            (Err(_), _) => false,
            (Ok(_), Mark::Unsaid) => !now,
            (Ok(all), Mark::Is(v)) => all == v,
            (Ok(_), Mark::Text(t)) => texts.is(t, &mut chain).unwrap_or(false),
        };
        if i == 0 {
            strict = right || now
        }
        if i == at {
            let there = chain.typed().is_ok_and(|x| x.all == want.all);
            o.whole &= there && right;
            if !there {
                // what was only believed is not, and it goes on from the film
                if !strict && !k.ahead && !o.past.is_empty() {
                    o.past.clear();
                    o.lacks = true
                }
                strict = true;
                if i + 1 < n && chain.from_film().is_err() {
                    chain.lost()
                }
            }
            continue;
        }
        if !(right || !strict && chain.typed().is_ok()) {
            (o.whole, o.lacks) = (false, true);
            continue;
        }
        o.whole &= right;
        if i < o.from {
            continue;
        }
        let Ok(x) = chain.typed() else { continue };
        let mut q = Project::clone(&x.p);
        (q.uuid, q.sealed) = (film.uuid.clone(), film.sealed.clone());
        // (jobs that came by no step after it was written)
        k.came[had..].iter().for_each(|c| _ = c.put(&mut q));
        if i == 0 {
            o.first = Known::of(x.p.clone(), Some(x)).ok()
        }
        if i < at { &mut o.past } else { &mut o.next }.push(said.step(q))
    }
    Some(o)
}
/// What came back of the files that lie there.
pub(super) struct Back {
    pub past: Vec<Step>,
    pub own: Said,
    pub next: Vec<Step>,
    /// Of `steps`, which goes on with the next step as it is: how many of its lines are before the first of these, what each line is known by, how many it has. None: it is written anew.
    pub goes_on: Option<(usize, Vec<u64>, usize)>,
    /// `steps` has steps that are not here.
    pub keeps: bool,
    /// Files that were put aside and are all here now.
    pub over: Vec<PathBuf>,
    /// The film is in none of the files, and goes on from what they lead to.
    pub ahead: bool,
}
/// `here`: the film that was opened. `ahead`: where it is in no line, it goes on from the last one, and this is its own.
pub(super) fn of(path: &Path, here: &Known, ahead: Option<Value>, left: &mut Option<Left>, end: Instant) -> Back {
    let mut b = Back { past: vec![], own: Said::default(), next: vec![], goes_on: None, keeps: false, over: vec![], ahead: false };
    let mut files = path.parent().map(kept::all).unwrap_or_default();
    let read = |f: &Path, want: &Known| -> Option<(Kept, Option<usize>)> {
        let (text, left) = match kept::bytes(f) {
            Ok(x) => x?,
            Err(e) => {
                logw!("steps", "{}: {e}", f.display());
                return None;
            }
        };
        if f != path && kept::lacks(&text, want.all) {
            return None;
        }
        let k = Kept::of(&text, left);
        drop(text);
        let at = if k.lines.is_empty() { None } else { place(&k, want, f == path, end) };
        Some((k, at))
    };
    // the history that has the film
    let (mut first, mut came, mut found) = (None, vec![], false);
    for i in 0..files.len() {
        let f = files[i].clone();
        let Some((mut k, at)) = read(&f, here) else {
            // (what cannot be read is not written over)
            b.keeps |= f == path && path.exists();
            continue;
        };
        if f == path {
            (*left, b.keeps) = (k.left, k.lines.len() > 1)
        }
        let Some(at) = at else { continue };
        found = true;
        let Some(a) = around(&mut k, at, here, true, end) else { break };
        (b.past, b.own, b.next) = (a.past, a.own, a.next);
        if f == path {
            b.keeps = a.lacks;
            b.goes_on = a.whole.then(|| (a.from, a.marks, k.count))
        } else if !a.lacks {
            b.over.push(f.clone())
        }
        first = if at == 0 { Some(None) } else { a.first.map(Some) };
        came = k.came;
        files.remove(i);
        break;
    }
    // or the one that it goes on from: the one that was written last
    let written = |f: &PathBuf| std::fs::metadata(f).and_then(|m| m.modified()).ok();
    if let (false, Some(v)) = (found, ahead)
        && let Some(i) = (0..files.len()).max_by_key(|i| written(&files[*i]))
        && let Ok(Some((text, left))) = kept::bytes(&files[i])
    {
        let mut k = Kept::of(&text, left);
        k.lines.push(Line { v, had: k.came.len() });
        (k.whole, k.ahead) = (false, true);
        let at = k.lines.len() - 1;
        if let Some(a) = around(&mut k, at, here, false, end) {
            (b.past, b.own, b.ahead) = (a.past, a.own, true);
            match files[i] == path {
                true => b.keeps = a.lacks,
                false if !a.lacks => b.over.push(files[i].clone()),
                false => {}
            }
            (first, came) = (a.first.map(Some), k.came);
            files.remove(i);
        }
    }
    // what was before its first state
    while let Some(want) = first.take() {
        let want = want.as_ref().unwrap_or(here);
        for i in 0..files.len() {
            let f = files[i].clone();
            if f == path || b.past.len() >= KEEP {
                continue;
            }
            let Some((mut k, Some(at))) = read(&f, want).filter(|x| x.1.is_some_and(|at| at > 0)) else { continue };
            let Some(a) = around(&mut k, at, want, false, end) else { break };
            if a.past.is_empty() {
                continue;
            }
            let mut past = a.past;
            for s in &mut past {
                (s.p.uuid, s.p.sealed) = (here.p.uuid.clone(), here.p.sealed.clone());
                came.iter().for_each(|c| _ = c.put(&mut s.p))
            }
            match b.past.first_mut() {
                None => b.own = a.own,
                Some(s) => { let Step { p, .. } = std::mem::replace(s, Said::default().step(Project::default())); *s = a.own.step(p) }
            }
            past.append(&mut b.past);
            (b.past, b.goes_on) = (past, None);
            if !a.lacks {
                b.over.push(f)
            }
            first = a.first.map(Some);
            files.remove(i);
            break;
        }
    }
    b
}
