//! Several editors of one project at the same time, people and agents: who changed what since a revision, reservations (leases) of objects, and
//! batches that go through although somebody else edited something else meanwhile.
use crate::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::{Duration, Instant};

/// States that are remembered.
const KEEP: usize = 400;
struct Seen {
    rev: u64,
    p: ProjectRef,
    actor: String,
}
#[derive(Clone, Debug)]
pub struct Lease {
    pub id: u64,
    pub actor: String,
    pub objects: Vec<Place>,
    pub note: String,
    pub until: Instant,
    pub length: Duration,
    project: String,
}
#[derive(Default)]
pub struct Together {
    log: Arc<Mutex<VecDeque<Seen>>>,
    leases: Mutex<(u64, Vec<Lease>)>,
    /// What an actor has to be told at its next call.
    news: Mutex<BTreeMap<String, Vec<String>>>,
}
/// Something an edit can be about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    Clip(Id),
    Media(Id),
    Track(Id),
    /// A whole timeline.
    Timeline(Id),
    /// A stretch of a timeline, frames.
    Stretch(Id, i64, i64),
    /// Settings of a timeline (size, rate, markers, master).
    Header(Id),
    Project,
}
impl Place {
    pub fn show(&self) -> String {
        match self {
            Place::Clip(i) => format!("clip:{i}"),
            Place::Media(i) => format!("media:{i}"),
            Place::Track(i) => format!("track:{i}"),
            Place::Timeline(i) => format!("timeline:{i}"),
            Place::Stretch(i, a, b) if *b >= i64::MAX / 4 => format!("timeline:{i} from frame {a} on"),
            Place::Stretch(i, a, b) => format!("timeline:{i} frames {a} to {b}"),
            Place::Header(i) => format!("the settings of timeline:{i}"),
            Place::Project => "the project's settings".into(),
        }
    }
}
/// What an edit changed. `at` keeps where each clip is, so that a reserved stretch, track or timeline covers it.
#[derive(Clone, Debug, Default)]
pub struct Touched {
    pub places: BTreeSet<Place>,
    /// Clip → (timeline, track, first frame, end frame), of both states.
    pub at: BTreeMap<Id, Vec<(Id, Id, i64, i64)>>,
    /// Names of clips, for people.
    pub names: BTreeMap<Id, String>,
    /// Track → timeline.
    pub tracks: BTreeMap<Id, Id>,
}
impl Touched {
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }
    /// Whether something reserved or changed by others is what this changed, or holds it.
    pub(crate) fn meets(&self, o: &Place) -> bool {
        if self.places.contains(o) {
            return true;
        }
        let clips = |f: &dyn Fn(&(Id, Id, i64, i64)) -> bool| self.at.values().flatten().any(f);
        match o {
            Place::Track(t) => clips(&|x| x.1 == *t),
            Place::Timeline(s) => clips(&|x| x.0 == *s) || self.places.iter().any(|p| matches!(p, Place::Header(h) | Place::Stretch(h, ..) | Place::Timeline(h) if h == s) || matches!(p, Place::Track(t) if self.tracks.get(t) == Some(s))),
            Place::Stretch(s, a, b) => clips(&|x| x.0 == *s && x.2 < *b && *a < x.3) || self.places.iter().any(|p| matches!(p, Place::Stretch(h, c, d) if h == s && c < b && a < d)),
            Place::Header(s) => self.places.contains(&Place::Timeline(*s)),
            Place::Clip(_) | Place::Media(_) | Place::Project => false,
        }
    }
    pub fn show(&self) -> Vec<String> {
        self.places
            .iter()
            .filter(|p| !matches!(p, Place::Stretch(..)))
            .map(|p| match p {
                Place::Clip(i) => self.names.get(i).filter(|n| !n.is_empty()).map_or_else(|| p.show(), |n| format!("{} {n}", p.show())),
                p => p.show(),
            })
            .collect()
    }
}
/// What differs between two states.
pub fn touched(a: &Project, b: &Project) -> Touched {
    let mut t = Touched::default();
    for id in a.media.keys().chain(b.media.keys()) {
        let same = match (a.media.get(id), b.media.get(id)) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x == y,
            _ => false,
        };
        if !same {
            t.places.insert(Place::Media(*id));
        }
    }
    // (what neither has read is the same, and stays so)
    for id in a.sequences.all_keys().chain(b.sequences.all_keys()).filter(|id| !a.sequences.same(id, &b.sequences)) {
        if !(a.sequences.contains_key(id) && b.sequences.contains_key(id)) {
            t.places.insert(Place::Timeline(*id));
            continue;
        }
        match (a.sequences.get(id), b.sequences.get(id)) {
            (Some(x), Some(y)) if Arc::ptr_eq(x, y) => {}
            (Some(x), Some(y)) => timeline(*id, x, y, &mut t),
            _ => {
                t.places.insert(Place::Timeline(*id));
            }
        }
    }
    let bare = |p: &Project| Project { media: Default::default(), sequences: Default::default(), ui: Value::Null, next_id: 0, active_sequence: 0, path: String::new(), ..p.clone() };
    if bare(a) != bare(b) {
        t.places.insert(Place::Project);
    }
    t
}
fn timeline(id: Id, a: &Sequence, b: &Sequence, t: &mut Touched) {
    let bare = |s: &Sequence| Sequence { video: vec![], audio: vec![], subs: vec![], ..s.clone() };
    // (in which order the tracks that both have stand)
    let order = |s: &Sequence, o: &Sequence| s.tracks().map(|t| t.id).filter(|i| o.track(*i).is_some()).collect::<Vec<Id>>();
    if bare(a) != bare(b) || order(a, b) != order(b, a) {
        t.places.insert(Place::Header(id));
    }
    let f = |s: &Sequence, x: Time| s.rate.to_frame_round(x);
    let home = |s: &Sequence, tr: &TrackRef, c: &Clip| (id, tr.id, f(s, c.start), f(s, c.end()));
    let index = |s: &Sequence| -> BTreeMap<Id, (TrackRef, ClipRef)> { s.tracks().flat_map(|t| t.clips.iter().map(move |c| (c.id, (t.clone(), c.clone())))).collect() };
    for tr in a.tracks().chain(b.tracks()) {
        let strip = |t: &TrackRef| Track { clips: vec![], ..(**t).clone() };
        match (a.track(tr.id), b.track(tr.id)) {
            (Some(x), Some(y)) if Arc::ptr_eq(x, y) || strip(x) == strip(y) => {}
            _ => {
                t.places.insert(Place::Track(tr.id));
                t.tracks.insert(tr.id, id);
            }
        }
    }
    let (ca, cb) = (index(a), index(b));
    for (k, (tr, c)) in &cb {
        match ca.get(k) {
            Some((u, d)) if u.id == tr.id && (Arc::ptr_eq(c, d) || c == d) => {}
            was => {
                t.places.insert(Place::Clip(*k));
                t.names.insert(*k, c.name.clone());
                let l = t.at.entry(*k).or_default();
                l.push(home(b, tr, c));
                if let Some((u, d)) = was {
                    l.push(home(a, u, d));
                    // one clip moved: the stretch it left and the one it is in now; everything behind, when much moved alike
                    if d.start != c.start || d.dur != c.dur {
                        let (p, q) = (home(a, u, d), home(b, tr, c));
                        t.places.insert(Place::Stretch(id, p.2.min(q.2), p.3.max(q.3)));
                    }
                } else {
                    let q = home(b, tr, c);
                    t.places.insert(Place::Stretch(id, q.2, q.3));
                }
            }
        }
    }
    for (k, (tr, c)) in &ca {
        if !cb.contains_key(k) {
            let p = home(a, tr, c);
            t.places.insert(Place::Clip(*k));
            t.places.insert(Place::Stretch(id, p.2, p.3));
            t.names.insert(*k, c.name.clone());
            t.at.entry(*k).or_default().push(p);
        }
    }
}
fn who(actor: &str) -> &str {
    match actor {
        "" => "somebody",
        a => a,
    }
}
/// People come first: what they do is never refused for a reservation.
fn person(actor: &str) -> bool {
    !actor.starts_with("agent:")
}
impl Together {
    pub fn of(doc: &Arc<pn_model::Document>) -> Together {
        let t = Together::default();
        let log = t.log.clone();
        log.lock().push_back(Seen { rev: doc.revision(), p: doc.snapshot(), actor: String::new() });
        doc.listen(move |p, rev| {
            let mut l = log.lock();
            // edits of several threads may be told in another order
            if l.iter().any(|s| s.rev == rev) {
                return;
            }
            let at = l.iter().rposition(|s| s.rev < rev).map_or(0, |i| i + 1);
            l.insert(at, Seen { rev, p: p.clone(), actor: pn_model::actor() });
            if l.len() > KEEP {
                l.pop_front();
            }
        });
        t
    }
    /// Steps after a revision up to another: (revision, actor, before, after). None when one of them is not known (any more).
    fn since(&self, from: u64, to: u64) -> Option<Vec<(u64, String, ProjectRef, ProjectRef)>> {
        // an edit is told to the log after it was made: one that was made a moment ago is waited for
        for _ in 0..200 {
            let l = self.log.lock();
            // also the one to begin with may have been made a moment ago: it is the newest, or between those that are known
            let Some(first) = l.iter().position(|s| s.rev == from) else {
                if from > to || l.front().is_none_or(|s| s.rev > from) {
                    return None;
                }
                drop(l);
                std::thread::sleep(Duration::from_millis(1));
                continue;
            };
            let n = (to.max(from) - from) as usize;
            let v: Vec<&Seen> = l.iter().skip(first).take(n + 1).collect();
            if v.len() == n + 1 && v[n].rev == to.max(from) {
                return Some(v.windows(2).map(|w| (w[1].rev, w[1].actor.clone(), w[0].p.clone(), w[1].p.clone())).collect());
            }
            drop(l);
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    }
    /// A project is not open any more: its states are let go of.
    pub(crate) fn let_go(&self, uuid: &str) {
        let none = ProjectRef::default();
        self.log.lock().iter_mut().filter(|s| s.p.uuid == uuid).for_each(|s| s.p = none.clone());
    }
    /// The project at a revision of this session, of the last `KEEP`.
    pub(crate) fn state(&self, rev: u64) -> Option<ProjectRef> {
        self.log.lock().iter().find(|s| s.rev == rev).map(|s| s.p.clone())
    }
    /// What an edit changed, by the revision it led to: against the one before it, which is waited for when it was made a moment ago.
    pub(crate) fn difference(&self, rev: u64) -> Option<Value> {
        let (_, _, x, y) = self.since(rev.checked_sub(1)?, rev)?.pop()?;
        Some(diff::project(&x, &y))
    }
    /// What others than `me` changed after a revision, by who.
    fn by_others(&self, from: u64, to: u64, me: &str) -> Option<Vec<(u64, String, Touched)>> {
        Some(self.since(from, to)?.into_iter().filter(|s| s.1 != me).map(|(r, a, x, y)| (r, a, touched(&x, &y))).filter(|s| !s.2.is_empty()).collect())
    }
    /// Clips of a timeline that differ between two revisions and are still there.
    pub(crate) fn changed_clips(&self, from: u64, to: u64, seq: Id) -> Result<BTreeSet<Id>> {
        let steps = self.since(from, to).with_context(|| format!("revision {from} is not known any more (the last {KEEP} states are)"))?;
        let Some((first, last)) = steps.first().zip(steps.last()).map(|(a, b)| (a.2.clone(), b.3.clone())) else { return Ok(BTreeSet::new()) };
        let t = touched(&first, &last);
        Ok(t.at.iter().filter(|(_, v)| v.iter().any(|x| x.0 == seq)).map(|x| *x.0).collect())
    }
    // ---------------------------------------------------------------- leases
    fn live(&self) -> Vec<Lease> {
        let mut l = self.leases.lock();
        let now = Instant::now();
        l.1.retain(|x| x.until > now);
        l.1.clone()
    }
    /// Refuses a change of what another agent reserved; a person's change goes through and the holder is told.
    pub(crate) fn respected(&self, before: &Project, after: &Project, dry: bool) -> Result<()> {
        let live = self.live();
        if live.is_empty() {
            return Ok(());
        }
        let me = pn_model::actor();
        let mine = live.iter().any(|l| l.actor == me);
        if live.iter().all(|l| l.actor == me || l.project != before.uuid) && !mine {
            return Ok(());
        }
        let t = touched(before, after);
        if mine {
            let mut l = self.leases.lock();
            for x in l.1.iter_mut().filter(|x| x.actor == me && x.objects.iter().any(|o| t.meets(o))) {
                // somebody who works keeps what they reserved
                x.until = x.until.max(Instant::now() + x.length);
            }
        }
        for l in live.iter().filter(|l| l.actor != me && l.project == before.uuid) {
            let Some(o) = l.objects.iter().find(|o| t.meets(o)) else { continue };
            let what = format!("{} is reserved by {} for {} s more{}", o.show(), who(&l.actor), l.until.saturating_duration_since(Instant::now()).as_secs() + 1, if l.note.is_empty() { String::new() } else { format!(" ({})", l.note) });
            if person(&me) {
                if dry {
                    continue;
                }
                self.news.lock().entry(l.actor.clone()).or_default().push(format!("{} changed {}, which you had reserved: read it again before you go on", if me == "person" { "the person" } else { who(&me) }, t.show().into_iter().take(4).collect::<Vec<_>>().join(", ")));
                continue;
            }
            bail!("{what}. Nothing was changed. Work on something else, wait, or see collab(op=list)");
        }
        Ok(())
    }
    pub(crate) fn take_news(&self, actor: &str) -> Vec<String> {
        self.news.lock().remove(actor).unwrap_or_default()
    }
    /// Reserves; what others hold already is refused as a whole.
    pub fn acquire(&self, project: &str, actor: &str, objects: Vec<Place>, length: Duration, note: &str) -> Result<Lease> {
        let live = self.live();
        for o in &objects {
            for l in live.iter().filter(|l| l.actor != actor && l.project == project) {
                if let Some(x) = l.objects.iter().find(|x| overlap(x, o)) {
                    bail!("{} is reserved by {} for {} s more ({}): nothing was reserved", x.show(), who(&l.actor), l.until.saturating_duration_since(Instant::now()).as_secs() + 1, if l.note.is_empty() { "no note" } else { &l.note });
                }
            }
        }
        let mut l = self.leases.lock();
        l.0 += 1;
        let x = Lease { id: l.0, actor: actor.into(), objects, note: note.into(), until: Instant::now() + length, length, project: project.into() };
        // reserving again renews
        l.1.retain(|y| y.actor != actor || y.objects != x.objects);
        l.1.push(x.clone());
        Ok(x)
    }
    pub fn release(&self, actor: &str, id: Option<u64>) -> usize {
        let mut l = self.leases.lock();
        let n = l.1.len();
        // a person may release anybody's
        l.1.retain(|x| !((x.actor == actor || person(actor)) && id.is_none_or(|i| i == x.id) && (id.is_some() || x.actor == actor)));
        n - l.1.len()
    }
}
fn overlap(a: &Place, b: &Place) -> bool {
    let seq = |p: &Place| match p {
        Place::Timeline(s) | Place::Stretch(s, ..) | Place::Header(s) => Some(*s),
        _ => None,
    };
    if a == b {
        return true;
    }
    match (a, b) {
        (Place::Stretch(s, p, q), Place::Stretch(t, x, y)) => s == t && p < y && x < q,
        (Place::Timeline(_), _) | (_, Place::Timeline(_)) => seq(a).is_some() && seq(a) == seq(b),
        _ => false,
    }
}
// ------------------------------------------------------------------ batches beside others
/// Runs `f` on a draft of the newest state and keeps the result when nothing it changed was changed by others since `expect`. An edit that
/// comes in meanwhile is looked at in the same way, and the batch is run again on the newer state.
pub fn rebased<R>(app: &App, a: &Args, label: &str, f: impl Fn() -> Result<R>) -> Result<(R, Value)> {
    let me = pn_model::actor();
    let dry = a.bool("dry_run") == Some(true);
    let doc = &app.engine.doc;
    let expect = match a.i64("expect_rev") {
        Some(r) => u64::try_from(r).unwrap_or(u64::MAX),
        None => doc.revision(),
    };
    let first = expect;
    let mut beside: Vec<String> = vec![];
    for _ in 0..8 {
        let (base, rev) = doc.now();
        let (r, draft) = app.on_draft(&base, &f)?;
        let mut mine = touched(&base, &draft);
        // what it names counts as touched, even when it happens to be as it was going to be: it was read and decided upon
        mine.places.extend(activity::addresses(a.raw()).iter().filter_map(|s| place_of(app, &json!(s)).ok()));
        let others = app.together.by_others(expect, rev, &me).with_context(|| format!("revision {expect} is too old (or of another project) to see what changed since; it is {rev} now. Read the state again and retry"))?;
        for (r, actor, t) in &others {
            let hit: Vec<String> = t.places.iter().filter(|p| mine.meets(p)).map(Place::show).collect();
            if !hit.is_empty() {
                bail!(
                    "{} was changed by {} in revision {r}, after revision {first} which this batch is based on. Nothing was applied. Read it again (timeline_get) and make the batch anew",
                    hit.into_iter().take(4).collect::<Vec<_>>().join(", "),
                    who(actor)
                );
            }
            let s = format!("{} changed {} (revision {r})", who(actor), brief(&t.show()));
            if !beside.contains(&s) {
                beside.push(s);
            }
        }
        let d = diff::project(&base, &draft);
        let mut info = json!({"rev": rev, "diff": d, "based_on": first});
        if !beside.is_empty() {
            info["beside"] = json!(beside);
        }
        if dry {
            info["dry_run"] = json!(true);
            return Ok((r, info));
        }
        let mut late = false;
        let done = doc.edit_in(bound::opened(), None, a.label(label), "", |p| {
            // (the revision and not the state: what came and went again has given numbers, which would be given once more)
            if doc.revision() != rev {
                late = true;
                bail!("late")
            }
            *p = draft.clone();
            Ok(())
        });
        match done {
            Ok(((), rev)) => {
                info["rev"] = json!(rev);
                return Ok((r, info));
            }
            // somebody was faster: what they did is looked at as well
            Err(_) if late => {}
            Err(e) => return Err(e),
        }
    }
    bail!("the project changes faster than this batch can be applied; nothing was applied. Reserve what you work on with collab(op=lease)")
}
fn brief(v: &[String]) -> String {
    let mut s = v.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    if v.len() > 3 {
        s += &format!(" and {} more", v.len() - 3)
    }
    s
}
// ------------------------------------------------------------------ the command
pub(crate) fn place_of(app: &App, v: &Value) -> Result<Place> {
    let s = v.as_str().with_context(|| format!("{v} is not an address like clip:12, track:V1, timeline:3, timeline:3@10-25, media:7"))?.trim();
    let p = app.project();
    let (head, range) = s.split_once('@').map_or((s, None), |(h, r)| (h, Some(r)));
    let (kind, rest) = head.split_once(':').with_context(|| format!("'{s}' is not an address like clip:12, track:V1, timeline:3, timeline:3@10-25 (seconds), media:7"))?;
    let seq = || p.active().cloned().context("no active timeline");
    Ok(match kind {
        "clip" => {
            let id = parse_id(rest).with_context(|| format!("'{s}' names no clip"))?;
            ensure!(p.sequences.having_id(id).any(|q| q.clip(id).is_some()), "there is no clip:{id}");
            Place::Clip(id)
        }
        "media" => {
            let id = parse_id(rest).filter(|i| p.media.contains_key(i)).with_context(|| format!("there is no {s}"))?;
            Place::Media(id)
        }
        "track" => Place::Track(track_of(&json!(rest), &*seq()?)?),
        "timeline" => {
            let id = parse_id(rest).filter(|i| p.sequences.contains_key(i)).with_context(|| format!("there is no timeline {rest}"))?;
            match range {
                None => Place::Timeline(id),
                Some(r) => {
                    let (a, b) = r.split_once('-').and_then(|(a, b)| Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))).filter(|(a, b)| b > a).with_context(|| format!("'{s}': the stretch is seconds, e.g. timeline:3@10-25"))?;
                    let q = &p.sequences[&id];
                    Place::Stretch(id, q.rate.to_frame_round(Time::from_secs(a)), q.rate.to_frame_round(Time::from_secs(b)))
                }
            }
        }
        "project" => Place::Project,
        k => bail!("'{s}': {k} cannot be reserved; clip, track, timeline (with @from-to in seconds), media and project: can"),
    })
}
pub(crate) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let t = &app.together;
    let me = c.actor;
    let show = |l: &Lease| json!({"lease": l.id, "by": who(&l.actor), "mine": l.actor == me, "objects": l.objects.iter().map(Place::show).collect::<Vec<_>>(), "seconds_left": l.until.saturating_duration_since(Instant::now()).as_secs() + 1, "note": l.note});
    Ok(match a.op() {
        "lease" => {
            let objects = a.list("objects").iter().map(|v| place_of(app, v)).collect::<Result<Vec<_>>>()?;
            ensure!(!objects.is_empty(), "objects is required: what you want to work on, e.g. [\"clip:12\", \"timeline:3@10-25\"]");
            let secs = a.f64("seconds").unwrap_or(120.0);
            ensure!((1.0..=3600.0).contains(&secs), "seconds: {secs} is outside 1 to 3600");
            let l = t.acquire(&app.project().uuid, me, objects, Duration::from_secs_f64(secs), a.str("note").unwrap_or(""))?;
            json!({"reserved": show(&l), "rev": app.engine.doc.revision(), "note": "Edits of other agents to these objects are refused while it lasts; every edit you make to them renews it. Release it when you are done: collab(op=release). A person is never refused; you are told at your next call."})
        }
        "follow" => crate::events::run(app, c, a)?,
        "join" => crate::sharing::join(app, a)?,
        "leave" => crate::sharing::leave(app, c)?,
        "cloud" => crate::cloud::run(app, c, a)?,
        "share" | "unshare" | "lock" | "unlock" | "refresh" | "say" => crate::sharing::run(app, a)?,
        "release" => {
            let id = a.i64("lease").and_then(|i| u64::try_from(i).ok());
            let n = t.release(me, id);
            ensure!(n > 0, "nothing of yours is reserved{}", id.map_or(String::new(), |i| format!(" under number {i}")));
            json!({"released": n})
        }
        "list" => {
            let uuid = app.project().uuid.clone();
            let mut active: BTreeMap<String, u64> = BTreeMap::new();
            for o in app.activity.log().iter().rev().take(200) {
                let e = active.entry(format!("agent:{}", o.client)).or_default();
                *e = (*e).max(o.at);
            }
            let mut o = json!({"rev": app.engine.doc.revision(), "leases": t.live().iter().filter(|l| l.project == uuid).map(show).collect::<Vec<_>>(), "agents": active.into_iter().map(|(k, v)| json!({"actor": k, "last_call_unix": v})).collect::<Vec<_>>()});
            let s = crate::sharing::told(app);
            if !s.is_null() {
                o["sharing"] = s
            }
            o
        }
        _ => {
            let rev = a.i64("since").and_then(|r| u64::try_from(r).ok()).context("since is required: the revision you read last")?;
            let now = app.engine.doc.revision();
            let steps = t.since(rev, now).with_context(|| format!("revision {rev} is not known any more (the last {KEEP} states are); it is {now} now. Read the state again"))?;
            let mine = a.bool("mine") == Some(true);
            let l: Vec<Value> = steps.iter().filter(|s| mine || s.1 != me).map(|(r, actor, x, y)| json!({"rev": r, "by": who(actor), "diff": diff::project(x, y)})).filter(|v| !v["diff"].as_object().is_some_and(|o| o.is_empty())).collect();
            json!({"since": rev, "rev": now, "changes": l, "unchanged": steps.is_empty()})
        }
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn film(n: usize) -> (Arc<App>, Vec<String>) {
        let app = App::new(Engine::new());
        let ctx = Ctx::none();
        app.call(&ctx, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 64]})).unwrap();
        let mut ids = vec![];
        for _ in 0..n {
            let o = app.call(&ctx, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"})).unwrap().json;
            ids.push(o["video"][0].as_str().unwrap().to_string());
        }
        (app, ids)
    }
    /// An edit may be told before the one that was made before it: what it changed is its own change all the same.
    #[test]
    fn a_difference_is_one_step() {
        let (app, v) = film(1);
        let rev = |turn: i64| {
            app.call(&Ctx::none(), "param_set", json!({"target": v[0], "values": {"rotation": turn}})).unwrap();
            app.engine.doc.revision()
        };
        let (a, b) = (rev(10), rev(20));
        assert_eq!(b, a + 1);
        let want = app.together.difference(b).unwrap().to_string();
        assert!(want.contains("10") && want.contains("20"), "{want}");
        // the one before it is told a moment later
        let late = {
            let mut l = app.together.log.lock();
            let i = l.iter().position(|s| s.rev == a).unwrap();
            (i, l.remove(i).unwrap())
        };
        let log = app.together.log.clone();
        let h = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            log.lock().insert(late.0, late.1)
        });
        assert_eq!(app.together.difference(b).unwrap().to_string(), want);
        h.join().unwrap();
        // one that is not known any more
        let first = app.together.log.lock()[0].rev;
        assert!(app.together.difference(first).is_none() && app.together.difference(b + 1000).is_none() && app.together.difference(0).is_none());
    }
    fn agent(n: &str) -> Ctx<'_> {
        Ctx { actor: n, ..Ctx::none() }
    }
    fn opacity(id: &str, v: i64) -> Value {
        json!({"tool": "param_set", "args": {"target": id, "values": {"opacity": v}}})
    }
    #[test]
    fn a_stale_batch_goes_through_beside_other_edits_and_not_over_them() {
        let (app, ids) = film(4);
        let rev = app.engine.doc.revision();
        app.call(&agent("agent:b"), "param_set", json!({"target": ids[1], "values": {"opacity": 50}})).unwrap();
        // strict: refused
        let strict = json!({"ops": [opacity(&ids[0], 30)], "expect_rev": rev});
        assert!(format!("{:#}", app.call(&agent("agent:a"), "batch", strict).err().unwrap()).contains("expected revision"));
        let o = app.call(&agent("agent:a"), "batch", json!({"ops": [opacity(&ids[0], 30)], "expect_rev": rev, "rebase": true})).unwrap().json;
        assert!(o["beside"][0].as_str().unwrap().contains("agent:b changed"), "{o}");
        let before = app.engine.doc.revision();
        let e = format!("{:#}", app.call(&agent("agent:a"), "batch", json!({"ops": [opacity(&ids[2], 30), opacity(&ids[1], 70)], "expect_rev": rev, "rebase": true})).err().unwrap());
        assert!(e.contains(&ids[1]) && e.contains("agent:b") && e.contains("Nothing was applied"), "{e}");
        assert_eq!(app.engine.doc.revision(), before);
        // one's own edits since then are no conflict
        app.call(&agent("agent:a"), "batch", json!({"ops": [opacity(&ids[0], 31)], "expect_rev": rev, "rebase": true})).unwrap();
        // what moves everything behind it meets an edit there
        app.call(&agent("agent:b"), "trim", json!({"op": "ripple", "clip": ids[0], "edge": "tail", "delta": "-5f"})).unwrap();
        let e = format!("{:#}", app.call(&agent("agent:a"), "batch", json!({"ops": [opacity(&ids[3], 10)], "expect_rev": rev, "rebase": true})).err().unwrap());
        assert!(e.contains("was changed by agent:b"), "{e}");
    }
    #[test]
    fn many_agents_lose_no_update() {
        // every agent adds one to a shared number and to its own, reading first: what is accepted was based on what was there
        let (app, ids) = film(5);
        let n = 4;
        let done = std::sync::atomic::AtomicUsize::new(0);
        let get = |app: &App, i: usize| app.project().active().unwrap().clip(parse_id(&ids[i]).unwrap()).unwrap().video.float(schemas::clip_video(), "rotation", Time::ZERO) as i64;
        std::thread::scope(|s| {
            for k in 0..n {
                let (app, ids, done, get) = (&app, &ids, &done, &get);
                s.spawn(move || {
                    let name = format!("agent:{k}");
                    let ctx = Ctx { actor: &name, ..Ctx::none() };
                    let mut ok = 0;
                    for _ in 0..400 {
                        if ok == 12 {
                            break;
                        }
                        let rev = app.engine.doc.revision();
                        let (shared, own) = (get(app, 4), get(app, k));
                        let set = |i: usize, v: i64| json!({"tool": "param_set", "args": {"target": ids[i], "values": {"rotation": v}}});
                        let r = app.call(&ctx, "batch", json!({"ops": [set(4, shared + 1), set(k, own + 1)], "expect_rev": rev, "rebase": true}));
                        match r {
                            Ok(_) => {
                                ok += 1;
                                done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            }
                            Err(e) => assert!(format!("{e:#}").contains("was changed by") || format!("{e:#}").contains("faster"), "{e:#}"),
                        }
                    }
                });
            }
        });
        let total = done.load(std::sync::atomic::Ordering::Relaxed) as i64;
        assert!(total >= n as i64, "somebody got through");
        assert_eq!(get(&app, 4), total, "every accepted batch counts once");
        assert_eq!((0..n).map(|k| get(&app, k)).sum::<i64>(), total);
    }
    #[test]
    fn leases_keep_agents_apart_and_never_a_person() {
        let (app, ids) = film(4);
        let (a, b) = (agent("agent:a"), agent("agent:b"));
        let o = app.call(&a, "collab", json!({"op": "lease", "objects": [ids[0], "timeline:1@4-6"], "seconds": 60, "note": "grading"}));
        // the timeline's id is not known beforehand
        let seq = app.project().active_sequence;
        let o = o.unwrap_or_else(|_| app.call(&a, "collab", json!({"op": "lease", "objects": [ids[0], format!("timeline:{seq}@4-6")], "seconds": 60, "note": "grading"})).unwrap()).json;
        assert!(o["reserved"]["seconds_left"].as_u64().unwrap() > 50, "{o}");
        let set = |c: &Ctx, id: &str, v: i64| app.call(c, "param_set", json!({"target": id, "values": {"opacity": v}}));
        let e = format!("{:#}", set(&b, &ids[0], 10).err().unwrap());
        assert!(e.contains("reserved by agent:a") && e.contains("grading") && e.contains("Nothing was changed"), "{e}");
        // the stretch from 4 to 6 seconds is the third clip
        assert!(set(&b, &ids[2], 10).is_err() && set(&b, &ids[1], 10).is_ok() && set(&a, &ids[0], 20).is_ok());
        // a ripple that moves the reserved stretch
        assert!(app.call(&b, "trim", json!({"op": "ripple", "clip": ids[1], "edge": "tail", "delta": "-5f"})).is_err());
        assert!(app.call(&b, "collab", json!({"op": "lease", "objects": [ids[0]]})).is_err());
        // a person is not refused; the agent is told
        assert!(set(&agent("person"), &ids[0], 40).is_ok());
        let o = set(&a, &ids[0], 50).unwrap().json;
        assert!(o["warnings"].to_string().contains("the person changed"), "{o}");
        assert_eq!(app.call(&a, "collab", json!({"op": "release"})).unwrap().json["released"], 1);
        assert!(set(&b, &ids[0], 10).is_ok());
        let e = format!("{:#}", app.call(&a, "collab", json!({"op": "lease", "objects": ["V1"]})).err().unwrap());
        assert!(e.contains("clip:12"), "{e}");
        // and it ends by itself
        app.call(&a, "collab", json!({"op": "lease", "objects": [ids[0]], "seconds": 1})).unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        assert!(set(&b, &ids[0], 11).is_ok());
    }
    #[test]
    fn what_others_did_is_told() {
        let (app, ids) = film(3);
        let rev = app.engine.doc.revision();
        app.call(&agent("agent:a"), "param_set", json!({"target": ids[0], "values": {"opacity": 10}})).unwrap();
        app.call(&agent("agent:b"), "edit", json!({"op": "rename", "clips": [ids[1]], "name": "new"})).unwrap();
        let o = app.call(&agent("agent:a"), "collab", json!({"op": "changes", "since": rev})).unwrap().json;
        let l = o["changes"].as_array().unwrap();
        assert!(l.len() == 1 && l[0]["by"] == "agent:b" && l[0]["diff"].to_string().contains("new"), "{o}");
        assert_eq!(app.call(&agent("agent:a"), "collab", json!({"op": "changes", "since": rev, "mine": true})).unwrap().json["changes"].as_array().unwrap().len(), 2);
        assert!(app.call(&agent("agent:a"), "collab", json!({"op": "changes", "since": 999999})).is_err());
    }
}
