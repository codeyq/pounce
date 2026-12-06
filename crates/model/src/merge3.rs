//! Taking one person's change out from under another's: three states of a project become one. `base` is what both started from, `ours` what is
//! there now, `theirs` what the change leads to. Undoing a step of one actor is the change from the state after the step to the state before it; files that
//! went their own ways from one state come together in `ways`.
use crate::model::*;
use crate::origins::Origin;
use pn_base::*;
use serde_json::{Map, Value, json};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
pub(crate) mod gapless;

/// Both sides changed the same thing differently.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Conflict {
    /// Address: "clip:12", "media:3", "timeline:5", "project".
    pub object: String,
    /// Which part of it.
    pub field: String,
    pub text: String,
}
/// Which one holds, where both changed one thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Ours,
    Theirs,
}
/// Somebody has decided about it.
pub(crate) type Decide<'a> = &'a dyn Fn(&Conflict) -> Option<Side>;
#[derive(Default)]
pub(crate) struct Ctx<'a> {
    pub out: Vec<Conflict>,
    /// What was decided, and how.
    pub settled: Vec<(Conflict, Side)>,
    pub decide: Option<Decide<'a>>,
    /// The first number that is free.
    pub next: Id,
    /// Who gave a number: of things that both have made one stands before the other, whichever side they are named on.
    pub whose: Option<&'a dyn Fn(Id) -> Option<Origin>>,
    /// `theirs` was written by something that does not share the film: what it adds comes in, and whatever it changes or takes away of `base` is a conflict, also
    /// where `ours` did not change it.
    pub strange: bool,
    /// What is otherwise now than either of them had it, in words.
    pub told: Vec<String>,
    /// The three that a gapless timeline came of, and what was said of it then: it comes of them again where clips of it are put back as one of them has them.
    pub gapless: BTreeMap<Id, ([SequenceRef; 3], Vec<String>)>,
}
impl Ctx<'_> {
    /// What nobody has decided stays as it is here.
    pub fn add(&mut self, object: &str, field: &str, text: impl Into<String>) -> Side {
        let x = Conflict { object: object.into(), field: field.into(), text: text.into() };
        match self.decide.and_then(|d| d(&x)) {
            Some(side) => {
                self.settled.push((x, side));
                side
            }
            None => {
                self.out.push(x);
                Side::Ours
            }
        }
    }
}
/// `ours` with the change from `base` to `theirs`. Fails with everything that stands in the way; nothing is decided by itself.
pub fn merge(base: &Project, ours: &Project, theirs: &Project) -> std::result::Result<Project, Vec<Conflict>> {
    let mut c = Ctx { next: base.next_id.max(ours.next_id).max(theirs.next_id), ..Ctx::default() };
    let mut p = all(base, ours, theirs, &mut c)?;
    p.next_id = c.next;
    if !c.out.is_empty() {
        return Err(c.out);
    }
    let bad = crate::validate::validate(&p);
    let before = crate::validate::validate(ours);
    let new: Vec<Conflict> = bad.into_iter().filter(|e| !before.contains(e)).map(|e| Conflict { object: "project".into(), field: String::new(), text: e }).collect();
    if new.is_empty() { Ok(p) } else { Err(new) }
}
/// Every part of it, with what stands in the way in `c`.
pub(crate) fn all(base: &Project, ours: &Project, theirs: &Project, c: &mut Ctx) -> std::result::Result<Project, Vec<Conflict>> {
    let mut p = match rest(base, ours, theirs, c) {
        Ok(p) => p,
        Err(e) => return Err(vec![Conflict { object: "project".into(), field: String::new(), text: format!("{e:#}") }]),
    };
    p.media = items(&base.media, &ours.media, &theirs.media, "media", c, &|m: &mut MediaItem, o: &MediaItem| m.offline = o.offline).into();
    // timelines
    let ids: BTreeSet<Id> = base.sequences.keys().chain(ours.sequences.keys()).chain(theirs.sequences.keys()).copied().collect();
    for id in ids {
        let (b, o, t) = (base.sequences.get(&id), ours.sequences.get(&id), theirs.sequences.get(&id));
        let same = |x: Option<&SequenceRef>, y: Option<&SequenceRef>| match (x, y) {
            (None, None) => true,
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x == y,
            _ => false,
        };
        let name = format!("timeline:{id}");
        if let (Some(b), Some(o), Some(t)) = (b, o, t)
            && gapless::is([b, o, t])
        {
            c.gapless.insert(id, ([b.clone(), o.clone(), t.clone()], vec![]));
        }
        let s = if same(o, t) || same(o, b) && (!c.strange || b.is_none()) {
            t.cloned()
        } else if same(t, b) {
            o.cloned()
        } else {
            match (b, o, t) {
                (Some(b), Some(o), Some(t)) if gapless::is([b, o, t]) => {
                    let k = c.told.len();
                    let s = gapless::sequence(b, o, t, &name, c, None);
                    let said = c.told[k..].to_vec();
                    c.gapless.entry(id).and_modify(|g| g.1 = said);
                    Some(Arc::new(s))
                }
                (Some(b), Some(o), Some(t)) => {
                    let s = sequence(b, o, t, &name, c);
                    Some(Arc::new(gapless::closed(s, o, t, &name, c)))
                }
                (b, o, t) => match c.add(&name, "", gone_text(c, b.is_some(), o.is_some(), t.is_some())) {
                    Side::Ours => o.cloned(),
                    Side::Theirs => t.cloned(),
                },
            }
        };
        match s {
            Some(s) => p.sequences.insert(id, s),
            None => p.sequences.remove(&id),
        };
    }
    if !p.sequences.contains_key(&p.active_sequence) {
        p.active_sequence = p.sequences.keys().next().copied().unwrap_or(0);
    }
    Ok(p)
}
/// Everything but media and timelines.
fn rest(base: &Project, ours: &Project, theirs: &Project, c: &mut Ctx) -> Result<Project> {
    let strip = |p: &Project| -> Result<Value> {
        let mut v = serde_json::to_value(Project { media: Default::default(), sequences: Default::default(), ..p.clone() })?;
        if let Some(o) = v.as_object_mut() {
            // which timeline is open and where the panels are is nobody's edit
            for k in ["next_id", "origins", "ui", "active_sequence", "snapshots"] {
                o.remove(k);
            }
        }
        Ok(v)
    };
    let v = value(Some(&strip(base)?), Some(&strip(ours)?), Some(&strip(theirs)?), "project", "", c).unwrap_or(json!({}));
    let mut p: Project = serde_json::from_value(v).context("the merged project cannot be read")?;
    p.path = ours.path.clone();
    p.foreign = ours.foreign.clone();
    p.uuid = ours.uuid.clone();
    p.ui = ours.ui.clone();
    p.snapshots = crate::named::join(&base.snapshots, &ours.snapshots, &theirs.snapshots, c)?;
    p.origins = ours.origins.clone();
    p.active_sequence = ours.active_sequence;
    Ok(p)
}
/// Objects by id, each merged by its members.
fn items<T>(b: &BTreeMap<Id, Arc<T>>, o: &BTreeMap<Id, Arc<T>>, t: &BTreeMap<Id, Arc<T>>, kind: &str, c: &mut Ctx, keep: &dyn Fn(&mut T, &T)) -> BTreeMap<Id, Arc<T>>
where
    T: PartialEq + Clone + serde::Serialize + serde::de::DeserializeOwned,
{
    let ids: BTreeSet<Id> = b.keys().chain(o.keys()).chain(t.keys()).copied().collect();
    let mut out = BTreeMap::new();
    for id in ids {
        let name = format!("{kind}:{id}");
        if let Some(x) = one(b.get(&id), o.get(&id), t.get(&id), &name, c, keep) {
            out.insert(id, x);
        }
    }
    out
}
fn one<T>(b: Option<&Arc<T>>, o: Option<&Arc<T>>, t: Option<&Arc<T>>, name: &str, c: &mut Ctx, keep: &dyn Fn(&mut T, &T)) -> Option<Arc<T>>
where
    T: PartialEq + Clone + serde::Serialize + serde::de::DeserializeOwned,
{
    let same = |x: Option<&Arc<T>>, y: Option<&Arc<T>>| match (x, y) {
        (None, None) => true,
        (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x == y,
        _ => false,
    };
    if same(o, t) || same(o, b) && (!c.strange || b.is_none()) {
        return t.cloned();
    }
    if same(t, b) {
        return o.cloned();
    }
    let (Some(b), Some(o), Some(t)) = (b, o, t) else {
        return match c.add(name, "", gone_text(c, b.is_some(), o.is_some(), t.is_some())) {
            Side::Ours => o.cloned(),
            Side::Theirs => t.cloned(),
        };
    };
    let v = (serde_json::to_value(&**b), serde_json::to_value(&**o), serde_json::to_value(&**t));
    let (Ok(b), Ok(ov), Ok(t)) = v else {
        c.add(name, "", "cannot be compared");
        return Some(o.clone());
    };
    let m = value(Some(&b), Some(&ov), Some(&t), name, "", c).unwrap_or(Value::Null);
    match serde_json::from_value::<T>(m) {
        Ok(mut x) => {
            keep(&mut x, o);
            Some(Arc::new(x))
        }
        Err(e) => {
            c.add(name, "", format!("the merged object cannot be read: {e}"));
            Some(o.clone())
        }
    }
}
/// A timeline: its own members, its tracks, and clips wherever they are.
fn sequence(b: &Sequence, o: &Sequence, t: &Sequence, name: &str, c: &mut Ctx) -> Sequence {
    let bare = |s: &Sequence| Arc::new(Sequence { video: vec![], audio: vec![], subs: vec![], ..s.clone() });
    let mut s = one(Some(&bare(b)), Some(&bare(o)), Some(&bare(t)), name, c, &|_, _| {}).map_or_else(|| o.clone(), |x| (*x).clone());
    // clips by id, with the track each is on
    type Home = (Id, ClipRef);
    let all = |s: &Sequence| -> BTreeMap<Id, Home> { s.tracks().flat_map(|t| t.clips.iter().map(move |c| (c.id, (t.id, c.clone())))).collect() };
    let (cb, co, ct) = (all(b), all(o), all(t));
    let same = |x: Option<&Home>, y: Option<&Home>| match (x, y) {
        (None, None) => true,
        (Some(x), Some(y)) => x.0 == y.0 && (Arc::ptr_eq(&x.1, &y.1) || x.1 == y.1),
        _ => false,
    };
    let ids: BTreeSet<Id> = cb.keys().chain(co.keys()).chain(ct.keys()).copied().collect();
    let mut clips: BTreeMap<Id, Vec<ClipRef>> = BTreeMap::new();
    for id in ids {
        let (b, o, t) = (cb.get(&id), co.get(&id), ct.get(&id));
        let at = format!("clip:{id}");
        let home = if same(o, t) || same(o, b) && (!c.strange || b.is_none()) {
            t.cloned()
        } else if same(t, b) {
            o.cloned()
        } else if let (Some(b), Some(o), Some(t)) = (b, o, t) {
            let track = if t.0 == b.0 || t.0 == o.0 {
                o.0
            } else if o.0 == b.0 && !c.strange {
                o.0
            } else {
                match c.add(&at, "track", "was moved to another track meanwhile") {
                    Side::Ours => o.0,
                    Side::Theirs => t.0,
                }
            };
            // two edits that each moved everything behind them: both hold. Where files come together, one that somebody took to another place is no such
            let shift = t.1.start - b.1.start;
            let moved = |c: &ClipRef, d: Time| if d.0 == 0 { c.clone() } else { Arc::new(Clip { start: c.start + d, ..(**c).clone() }) };
            let flows = || c.decide.is_none() || [&co, &ct].into_iter().all(|x| flow(&cb, x, id));
            let both = o.1.start != b.1.start && shift.0 != 0 && flows();
            let base = if both { moved(&b.1, o.1.start - b.1.start) } else { b.1.clone() };
            let their = if both { moved(&t.1, o.1.start - t.1.start) } else { t.1.clone() };
            let m = one(Some(&base), Some(&o.1), Some(&their), &at, c, &|_, _| {}).unwrap_or(o.1.clone());
            Some((track, if both { moved(&m, shift) } else { m }))
        } else if let (Some(b), None, Some(x), old) | (Some(b), Some(x), None, old) = (b, o, t, if o.is_none() { &ct } else { &co })
            && c.decide.is_some()
            && !c.strange
            && b.0 == x.0
            && (b.1 == x.1 || *b.1 == Clip { start: b.1.start, ..(*x.1).clone() } && flow(&cb, old, id))
        {
            // (deleted by one, and by the other only moved along with the rest)
            None
        } else {
            match c.add(&at, "", gone_text(c, b.is_some(), o.is_some(), t.is_some())) {
                Side::Ours => o.cloned(),
                Side::Theirs => t.cloned(),
            }
        };
        if let Some((track, clip)) = home {
            clips.entry(track).or_default().push(clip);
        }
    }
    // what one side made behind a place where the other one rippled moves along with all that lay there, as if it was made after
    let (ro, rt) = (ripples(&cb, &co), ripples(&cb, &ct));
    for (track, l) in clips.iter_mut() {
        for x in l.iter_mut().filter(|x| !cb.contains_key(&x.id)) {
            let (other, maker) = match (co.contains_key(&x.id), ct.contains_key(&x.id)) {
                (true, false) => (&rt, Side::Ours),
                (false, true) => (&ro, Side::Theirs),
                _ => continue,
            };
            let Some(((_, d), own)) = other.0.get(track).map(|r| (*r, true)).or(other.1.map(|r| (r, false))).filter(|(r, _)| x.start >= r.0) else { continue };
            // (on a track that had nothing behind the place, a ripple of other tracks alone cannot be told from one of all tracks: whoever brings them together says)
            if !own && c.decide.is_some() {
                let label = |k: Id| Some(o.track_label(k)).filter(|l| !l.is_empty()).unwrap_or_else(|| t.track_label(k));
                let rippled = other.0.keys().map(|k| label(*k)).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ");
                let on = label(*track);
                let text = format!("lies on {on} behind the place where {rippled} was rippled; {on} had nothing behind that place, so whether it moves along with that ripple cannot be told");
                if c.add(&format!("clip:{}", x.id), "start", text) == maker {
                    continue;
                }
            }
            Arc::make_mut(x).start += d;
        }
    }
    s.markers.sort_by_key(|m| m.t);
    // what lies over another one that is there: it goes to a track of its own
    let mut apart = |tr: TrackRef, l: Vec<ClipRef>, c: &mut Ctx, out: &mut Vec<TrackRef>| {
        let id = tr.id;
        let mut laid: Vec<ClipRef> = vec![];
        let mut aside: Vec<ClipRef> = vec![];
        for x in l {
            let Some(w) = laid.last().filter(|w| w.end() > x.start).cloned() else {
                laid.push(x);
                continue;
            };
            // (it came to lie there by the other side's doing)
            let theirs = |x: &ClipRef| co.get(&x.id).is_none_or(|h| h.0 != id || (h.1.start, h.1.dur) != (x.start, x.dur));
            let (here, there) = if theirs(&w) && !theirs(&x) { (&x, &w) } else { (&w, &x) };
            let (of, over) = if c.decide.is_some() { (there, here) } else { (&w, &x) };
            let side = c.add(&format!("clip:{}", of.id), "start", format!("would lie over clip:{}, which is there now", over.id));
            let (stays, goes) = if side == Side::Ours { (here.clone(), there.clone()) } else { (there.clone(), here.clone()) };
            if stays.id == x.id {
                laid.pop();
                // (it may lie over more of them)
                while laid.last().is_some_and(|y| y.end() > x.start) {
                    aside.extend(laid.pop())
                }
                laid.push(x)
            }
            aside.push(goes)
        }
        out.push(Arc::new(Track { clips: laid, ..(*tr).clone() }));
        while !aside.is_empty() {
            aside.sort_by_key(|x| (x.start, x.id));
            let (mut on, mut more): (Vec<ClipRef>, Vec<ClipRef>) = (vec![], vec![]);
            for x in aside {
                if on.last().is_none_or(|y| y.end() <= x.start) { on.push(x) } else { more.push(x) }
            }
            aside = more;
            let (n, kind) = (c.next, tr.kind);
            c.next += 1;
            out.push(Arc::new(Track { id: n, kind, clips: on, ..Default::default() }))
        }
    };
    s.video = lay("video", [&b.video, &o.video, &t.video], &mut clips, name, c, &mut apart, None);
    s.audio = lay("audio", [&b.audio, &o.audio, &t.audio], &mut clips, name, c, &mut apart, None);
    s.subs = lay("subs", [&b.subs, &o.subs, &t.subs], &mut clips, name, c, &mut apart, None);
    s
}
/// The tracks of one kind, in order; `put` lays what comes onto each, by its time.
type Put<'a> = &'a mut dyn FnMut(TrackRef, Vec<ClipRef>, &mut Ctx, &mut Vec<TrackRef>);
/// Where a track is only room (gapless): of what lies on one that goes, the track on which the side that took it away has a clip, and what comes so (the clip, the
/// track that goes, that one).
type Aside<'a> = Option<(&'a dyn Fn(Id, Side) -> Option<Id>, &'a mut Vec<(ClipRef, Id, Id)>)>;
fn lay(kind: &str, [b, o, t]: [&[TrackRef]; 3], clips: &mut BTreeMap<Id, Vec<ClipRef>>, name: &str, c: &mut Ctx, put: Put, mut aside: Aside) -> Vec<TrackRef> {
    let find = |l: &[TrackRef], id: Id| l.iter().find(|x| x.id == id).map(|x| Arc::new(Track { clips: vec![], ..(**x).clone() }));
    let ids = |l: &[TrackRef]| l.iter().map(|x| x.id).collect::<Vec<Id>>();
    // (of what both made, where nobody noted who gave the numbers: by what it is and what lies on it, whichever side it is named on; numbers are those of one
    // side, which are others in the other order)
    let what = |id: &Id| {
        let Some(x) = o.iter().chain(t).find(|x| x.id == *id) else { return String::new() };
        let mut clips = x.clips.clone();
        clips.iter_mut().for_each(|c| crate::merge::map_clip(c, &|n: &mut Id| *n = 0));
        serde_json::to_string(&Track { id: 0, clips, ..(**x).clone() }).unwrap_or_default()
    };
    let first = { let w = c.whose; move |x: &Id, y: &Id| by_origin(w, *x, *y).then_with(|| if x == y { Ordering::Equal } else { what(x).cmp(&what(y)) }) };
    let strange = c.strange;
    let order = order(&ids(b), &ids(o), &ids(t), &first, strange, &mut || c.add(name, &format!("{kind}.order"), "the tracks were put into another order meanwhile"));
    let mut out = vec![];
    for id in order {
        let Some(tr) = one(find(b, id).as_ref(), find(o, id).as_ref(), find(t, id).as_ref(), &format!("track:{id}"), c, &|_, _| {}) else {
            // (the one that has it as it was)
            let kept = if o.iter().any(|x| x.id == id) { (Side::Ours, find(o, id)) } else { (Side::Theirs, find(t, id)) };
            let mut l = clips.remove(&id).unwrap_or_default();
            // (what the one who took it away has elsewhere, they did not take away: where the track goes, it goes elsewhere)
            let takes = if kept.0 == Side::Ours { Side::Theirs } else { Side::Ours };
            let elsewhere = |x: &ClipRef| aside.as_ref().and_then(|a| a.0(x.id, takes));
            if l.iter().any(|x| elsewhere(x).is_none()) && c.add(&format!("track:{id}"), "", "has clips that were put there meanwhile, and would have to be deleted") == kept.0 {
                l.sort_by_key(|x| (x.start, x.id));
                out.extend(kept.1.map(|tr| Arc::new(Track { clips: l, ..(*tr).clone() })));
                continue;
            }
            let homeless: Vec<(ClipRef, Id, Id)> = l.iter().filter_map(|x| Some((x.clone(), id, elsewhere(x)?))).collect();
            if let Some((_, out)) = &mut aside {
                out.extend(homeless)
            }
            continue;
        };
        let mut l = clips.remove(&id).unwrap_or_default();
        l.sort_by_key(|x| (x.start, x.id));
        put(tr, l, c, &mut out)
    }
    out
}
/// Where a side rippled: of each track, the place behind which all that was there moved by one length, and what did not move is before it; and the same of all
/// tracks, where every one that moved moved so (a ripple of all tracks), for those that had nothing there. A ripple is told by what made it: the clip before that
/// place is longer or shorter by that length, or went, or something that long came in before it; a clip that was moved alone is none.
type Ripples = (BTreeMap<Id, (Time, Time)>, Option<(Time, Time)>);
fn ripples(base: &BTreeMap<Id, (Id, ClipRef)>, now: &BTreeMap<Id, (Id, ClipRef)>) -> Ripples {
    type Was<'a> = (&'a ClipRef, Option<&'a ClipRef>);
    let mut of: BTreeMap<Id, Vec<Was>> = BTreeMap::new();
    for (id, (track, c)) in base {
        of.entry(*track).or_default().push((c, now.get(id).filter(|n| n.0 == *track).map(|n| &n.1)))
    }
    let came = |track: Id, at: Time, d: Time| now.values().any(|(t, n)| *t == track && !base.contains_key(&n.id) && n.start <= at && n.dur == d);
    let (mut maybe, mut still) = (vec![], vec![]);
    for (track, mut l) in of {
        l.sort_by_key(|x| (x.0.start, x.0.id));
        let shift = |x: &Was| x.1.map(|n| n.start - x.0.start);
        let there: Vec<usize> = (0..l.len()).filter(|i| l[*i].1.is_some()).collect();
        let Some(k) = there.iter().copied().find(|i| shift(&l[*i]).is_some_and(|d| d.0 != 0)) else {
            still.extend(there.iter().map(|i| l[*i].0.start));
            continue;
        };
        let d = shift(&l[k]).unwrap_or_default();
        if !there.iter().filter(|i| **i >= k).all(|i| shift(&l[*i]) == Some(d)) {
            continue;
        }
        still.extend(there.iter().filter(|i| **i < k).map(|i| l[*i].0.start));
        let made = k > 0 && l[k - 1].1.map_or(d.0 < 0, |p| p.end() - l[k - 1].0.end() == d) || came(track, l[k].0.start + d, d);
        maybe.push((track, l[k].0.start, d, made));
    }
    let lengths: BTreeSet<i64> = maybe.iter().filter(|x| x.3).map(|x| x.2.0).collect();
    let each: BTreeMap<Id, (Time, Time)> = maybe.iter().filter(|x| lengths.contains(&x.2.0)).map(|x| (x.0, (x.1, x.2))).collect();
    let at = each.values().map(|x| x.0).min();
    let all = match (at, lengths.first()) {
        (Some(at), Some(d)) if lengths.len() == 1 && maybe.iter().all(|x| x.2.0 == *d) && still.iter().all(|s| *s < at) => Some((at, Time(*d))),
        _ => None,
    };
    (each, all)
}
/// The clip was moved along: all that lies behind it on its track was as well, and the next one is as far from it as it was; where nothing does, something before it
/// made room or left some.
fn flow(base: &BTreeMap<Id, (Id, ClipRef)>, now: &BTreeMap<Id, (Id, ClipRef)>, id: Id) -> bool {
    let (Some((track, c)), Some((on, n))) = (base.get(&id), now.get(&id)) else { return false };
    if on != track {
        return false;
    }
    let d = n.start - c.start;
    let others = || base.values().filter(|x| x.0 == *track && x.1.id != id).map(|x| &x.1);
    let is = |x: &ClipRef| now.get(&x.id).filter(|n| n.0 == *track).map(|n| &n.1);
    let behind: Vec<(&ClipRef, &ClipRef)> = others().filter(|x| x.start > c.start).filter_map(|x| is(x).map(|n| (x, n))).collect();
    match behind.iter().min_by_key(|x| x.0.start) {
        Some((x, y)) => (y.start - n.end() == x.start - c.end() || y.start - x.start == d) && behind.iter().all(|(x, y)| x.start != y.start),
        None => {
            let before = others().filter(|x| x.start < c.start).max_by_key(|x| x.start);
            before.is_some_and(|p| is(p).is_none_or(|n| n.end() - p.end() == d)) || now.values().any(|n| n.0 == *track && !base.contains_key(&n.1.id) && n.1.end() <= c.start + d)
        }
    }
}
/// A JSON value: members one by one, lists of things with ids by id, everything else as a whole.
pub fn value(b: Option<&Value>, o: Option<&Value>, t: Option<&Value>, object: &str, path: &str, c: &mut impl Conflicts) -> Option<Value> {
    let strange = c.strange();
    if o == t || o == b && !strange {
        return t.cloned();
    }
    if t == b {
        return o.cloned();
    }
    // (written by something that does not share it: a thing that it made comes in as it is)
    if strange && b.is_none() && o.is_none() && whole_or_not(object, path) {
        return t.cloned();
    }
    let at = |k: &str| if path.is_empty() { k.to_string() } else { format!("{path}.{k}") };
    let empty = Map::new();
    let obj = |v: Option<&'_ Value>| -> Option<Map<String, Value>> {
        match v {
            None => Some(empty.clone()),
            Some(Value::Object(m)) => Some(m.clone()),
            _ => None,
        }
    };
    // what is there or not as a whole has no parts that could be there by themselves
    if whole_or_not(object, path) && [b, o, t].into_iter().flatten().all(Value::is_object) {
        match (b, o, t) {
            (Some(_), None, Some(_)) => return match c.conflict(object, path, GONE.into()) { Side::Ours => None, Side::Theirs => t.cloned() },
            (Some(_), Some(_), None) => return match c.conflict(object, path, (if o == b { TAKEN } else { GOES }).into()) { Side::Ours => o.cloned(), Side::Theirs => None },
            (None, Some(_), Some(_)) => return match c.conflict(object, path, "was made differently meanwhile".into()) { Side::Ours => o.cloned(), Side::Theirs => t.cloned() },
            _ => {}
        }
    }
    // a member that one side does not have is an empty one: sparse files leave out defaults
    // (keyframes of axes and those of the whole are one thing: of two changes of them one holds)
    let axes = [b, o, t].into_iter().flatten().any(|v| v.get("k").is_some_and(Value::is_array) && v.get("axes").is_some_and(Value::is_array));
    let whole = !axes && [b, o, t].iter().any(|v| matches!(v, Some(Value::Object(_))));
    if let (true, Some(mb), Some(mo), Some(mt)) = (whole, obj(b), obj(o), obj(t)) {
        let mut m = Map::new();
        let mut keys: Vec<&String> = mo.keys().collect();
        keys.extend(mt.keys().filter(|k| !mo.contains_key(*k)));
        for k in keys {
            if let Some(v) = value(mb.get(k), mo.get(k), mt.get(k), object, &at(k), c) {
                m.insert(k.clone(), v);
            }
        }
        return Some(Value::Object(m));
    }
    let list = |v: Option<&Value>| -> Option<Vec<(Value, Value)>> {
        match v {
            None => Some(vec![]),
            Some(Value::Array(l)) => l.iter().map(|x| name_of(object, path, x).map(|i| (i, x.clone()))).collect(),
            _ => None,
        }
    };
    if let (Some(lb), Some(lo), Some(lt)) = (list(b), list(o), list(t)) {
        let ids = |l: &[(Value, Value)]| l.iter().map(|x| x.0.to_string()).collect::<Vec<_>>();
        // (by name: lists of thousands, a bin for every day of a long work)
        fn index<'a>(l: &'a [(Value, Value)], ids: &[String]) -> std::collections::HashMap<String, &'a Value> {
            let mut m = std::collections::HashMap::with_capacity(l.len());
            for (k, x) in ids.iter().zip(l) {
                m.entry(k.clone()).or_insert(&x.1);
            }
            m
        }
        let get = |m: &std::collections::HashMap<String, &Value>, id: &str| m.get(id).map(|x| (*x).clone());
        // (lists that are in the order of times, or in none)
        let loose = path.rsplit('.').next().is_some_and(|k| LOOSE.contains(&k)) || path.contains("by_ai.");
        let (lb_, lo_, lt_) = (ids(&lb), ids(&lo), ids(&lt));
        let (mb, mo, mt) = (index(&lb, &lb_), index(&lo, &lo_), index(&lt, &lt_));
        let mut met = false;
        // (of what both made, where nobody noted who gave the numbers: by what it is, whichever side it is named on)
        let said = std::cell::RefCell::new(std::collections::HashMap::<String, String>::new());
        let what = |k: &String| {
            said.borrow_mut()
                .entry(k.clone())
                .or_insert_with(|| {
                    let mut x = get(&mo, k).or_else(|| get(&mt, k)).unwrap_or_default();
                    if let Some(m) = x.as_object_mut() {
                        m.remove("id");
                    }
                    x.to_string()
                })
                .clone()
        };
        let by_what = |first: &dyn Fn(&String, &String) -> Ordering, x: &String, y: &String| first(x, y).then_with(|| if x == y { Ordering::Equal } else { what(x).cmp(&what(y)) });
        let mut by = { let f = c.first(); order(&lb_, &lo_, &lt_, &|x, y| by_what(&*f, x, y), strange && !loose, &mut || { met = true; Side::Ours }) };
        if met && !loose && c.conflict(object, &at("order"), "was put into another order meanwhile".into()) == Side::Theirs {
            let f = c.first();
            by = order(&lb_, &lo_, &lt_, &|x, y| by_what(&*f, x, y), strange, &mut || Side::Theirs)
        }
        let mut out = vec![];
        for id in by {
            let (x, y, z) = (get(&mb, &id), get(&mo, &id), get(&mt, &id));
            // (one of a list is there or not)
            let v = match (&x, &y, &z) {
                (None, None, Some(z)) if strange => Some(z.clone()),
                (Some(x), None, Some(z)) if x != z => match c.conflict(object, &at(&id), GONE.into()) { Side::Ours => None, Side::Theirs => Some(z.clone()) },
                (Some(x), Some(y), None) if x != y || strange => match c.conflict(object, &at(&id), (if x == y { TAKEN } else { GOES }).into()) { Side::Ours => Some(y.clone()), Side::Theirs => None },
                _ => value(x.as_ref(), y.as_ref(), z.as_ref(), object, &at(&id), c),
            };
            out.extend(v)
        }
        return Some(Value::Array(out));
    }
    let show = |v: Option<&Value>| v.map_or("nothing".to_string(), |v| { let s = v.to_string(); if s.len() > 60 { format!("{}…", s.chars().take(60).collect::<String>()) } else { s } });
    let what = if strange && o == b { "was changed in what was written over the film; it" } else { "" };
    match c.conflict(object, path, format!("{what}{}is {} now; it was {} and would become {}", if what.is_empty() { "" } else { " " }, show(o), show(b), show(t))) {
        Side::Ours => o.cloned(),
        Side::Theirs => t.cloned(),
    }
}
const GONE: &str = "was deleted meanwhile";
const GOES: &str = "was changed meanwhile, and would have to be deleted";
/// Taken out by something that does not share the film.
const TAKEN: &str = "is not in what was written over the film by something that does not share it";
/// Why a thing that is there on one side only is a conflict.
fn gone_text(c: &Ctx, b: bool, o: bool, t: bool) -> &'static str {
    match (b, o, t) {
        (true, true, false) if c.strange => TAKEN,
        (_, false, _) => GONE,
        (_, _, false) => GOES,
        _ => "was made differently meanwhile",
    }
}
/// Lists whose order nobody has chosen.
const LOOSE: &[&str] = &["markers", "comments", "keywords", "flags", "marks", "snapshots"];
/// What is there or is not there: it has no parts that stand for themselves, as settings that are left out where they are as usual have.
fn whole_or_not(object: &str, path: &str) -> bool {
    let (up, last) = path.rsplit_once('.').unwrap_or(("", path));
    let of_things = matches!((object, up), ("project", "comps" | "story.recipes" | "story.variants")) || up.ends_with(".made");
    of_things || ["grade", "pre", "post", "original", "head", "tail", "stabilization", "keys_from", "data", "outline", "light", "inner", "template", "chapter"].contains(&last)
}
fn by_origin(whose: Option<&dyn Fn(Id) -> Option<Origin>>, x: Id, y: Id) -> Ordering {
    let of = |n: Id| whose.and_then(|w| w(n));
    match (of(x), of(y)) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => Ordering::Equal,
    }
}
/// The order of what is in a list. Of what both have: that of the side that put it into another one; where both did, and not into the same, somebody decides (`both`).
/// What only one of them has stands behind what it stands behind there, at the beginning where it stands there at the beginning, and at the end likewise.
/// `strange`: where `theirs` alone put them into another order, that is asked as well.
fn order<K: Ord + Clone>(b: &[K], o: &[K], t: &[K], first: &dyn Fn(&K, &K) -> Ordering, strange: bool, both: &mut dyn FnMut() -> Side) -> Vec<K> {
    let set = |l: &[K]| l.iter().cloned().collect::<BTreeSet<K>>();
    let (sb, so, st) = (set(b), set(o), set(t));
    let of = |l: &[K], f: &dyn Fn(&K) -> bool| { let mut seen = BTreeSet::new(); l.iter().filter(|k| f(k) && seen.insert((*k).clone())).cloned().collect::<Vec<K>>() };
    let in_both = |k: &K| so.contains(k) && st.contains(k);
    let (x, y) = (of(o, &in_both), of(t, &in_both));
    let core = if x == y {
        x
    } else {
        let known = |k: &K| in_both(k) && sb.contains(k);
        let (kb, ko, kt) = (of(b, &known), of(o, &known), of(t, &known));
        // (things that both know and that are new to what is common stand otherwise)
        let any = || x.iter().zip(&y).map(|(p, q)| first(p, q)).find(|c| c.is_ne()).is_some_and(Ordering::is_gt);
        match (ko == kb, kt == kb) {
            (true, false) if !strange => y,
            (false, true) => x,
            _ if ko == kt => if any() { y } else { x },
            _ => match both() { Side::Ours => x, Side::Theirs => y },
        }
    };
    // runs of what one side alone has: behind which one, and at the end
    type Runs<K> = (BTreeMap<Option<K>, Vec<K>>, Vec<K>);
    let runs = |l: &[K]| -> Runs<K> {
        let (mut m, mut run, mut behind) = (BTreeMap::new(), vec![], None);
        let mut seen = BTreeSet::new();
        for k in l.iter().filter(|k| seen.insert((*k).clone())) {
            if in_both(k) {
                m.insert(behind, std::mem::take(&mut run));
                behind = Some(k.clone())
            } else {
                run.push(k.clone())
            }
        }
        (m, run)
    };
    let (mut ro, mut rt) = (runs(o), runs(t));
    let join = |x: Vec<K>, y: Vec<K>| -> Vec<K> {
        match (x.first(), y.first()) {
            (Some(p), Some(q)) if first(p, q).is_gt() => [y, x].concat(),
            _ => [x, y].concat(),
        }
    };
    // (where there is nothing that both have: each as it stands there)
    let mut out = join(ro.0.remove(&None).unwrap_or_default(), rt.0.remove(&None).unwrap_or_default());
    for k in core {
        out.push(k.clone());
        let k = Some(k);
        out.extend(join(ro.0.remove(&k).unwrap_or_default(), rt.0.remove(&k).unwrap_or_default()))
    }
    out.extend(join(ro.1, rt.1));
    out
}
/// By what one of a list is known: its number, or what nothing else in that list has.
fn name_of(object: &str, path: &str, x: &Value) -> Option<Value> {
    let by = |k: &str| x.get(k).filter(|i| !i.is_null()).cloned();
    match (object, path) {
        ("project", "luts") => return by("path"),
        ("project", "media_fields" | "targets") => return by("name"),
        ("project", "lut_dirs" | "writing.words" | "writing.fonts") => return x.is_string().then(|| x.clone()),
        _ => {}
    }
    // (what an AI did: a set of names)
    if (path.rsplit('.').next().is_some_and(|k| k == "keywords" || k == "flags") || path.starts_with("by_ai.") || path.contains(".by_ai.")) && x.is_string() {
        return Some(x.clone());
    }
    by("id").or_else(|| by("uid"))
}
/// Where conflicts go.
pub trait Conflicts {
    /// What holds.
    fn conflict(&mut self, object: &str, field: &str, text: String) -> Side;
    /// Which of two that both have made stands first, by their names as they are written.
    fn first(&self) -> Box<dyn Fn(&String, &String) -> Ordering + '_> {
        Box::new(|_, _| Ordering::Equal)
    }
    /// `theirs` was written by something that does not share the film (`Ctx::strange`).
    fn strange(&self) -> bool {
        false
    }
}
impl Conflicts for Ctx<'_> {
    fn conflict(&mut self, object: &str, field: &str, text: String) -> Side {
        self.add(object, field, text)
    }
    fn strange(&self) -> bool {
        self.strange
    }
    fn first(&self) -> Box<dyn Fn(&String, &String) -> Ordering + '_> {
        let w = self.whose;
        Box::new(move |x, y| match (x.parse::<Id>(), y.parse::<Id>()) {
            (Ok(x), Ok(y)) => by_origin(w, x, y),
            _ => x.cmp(y),
        })
    }
}
impl Conflicts for Vec<Conflict> {
    fn conflict(&mut self, object: &str, field: &str, text: String) -> Side {
        self.push(Conflict { object: object.into(), field: field.into(), text });
        Side::Ours
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit as ed;
    use crate::params::{Keyframe, ParamSet};
    fn film() -> (Project, Id, Vec<Id>) {
        let mut p = Project::default();
        let s = ed::new_sequence(&mut p, "A", FrameRate::new(25, 1), 64, 64, 2, 1).unwrap();
        let mut ids = vec![];
        for i in 0..6 {
            let spec = ed::SourceSpec { kind: ClipKind::Generator, generator: "solid".into(), src_out: Some(Time::SECOND * 2), src_in: Some(Time::ZERO), ..Default::default() };
            let track = p.seq(s).unwrap().video[0].id;
            let r = ed::place(&mut p, s, &spec, ed::PlaceMode::Overwrite, Time::SECOND * (2 * i), Some(track), None, None).unwrap();
            ids.extend(r.video);
        }
        (p, s, ids)
    }
    /// One moved a keyframe of the whole, the other gave every axis its own (which says the same at its times): they are two changes of one thing, and what is there stays.
    #[test]
    fn keyframes_of_axes_and_of_the_whole_are_one_thing() {
        let s = crate::schemas::clip_video();
        let of = |f: &dyn Fn(&mut ParamSet)| {
            let mut p = ParamSet::default();
            p.set_keys(s, "position", vec![Keyframe::vec(Time::ZERO, [0.0; 4]), Keyframe::vec(Time::SECOND, [10.0, 20.0, 0.0, 0.0])]).unwrap();
            f(&mut p);
            serde_json::to_value(&p).unwrap()
        };
        let was = of(&|_| {});
        let moved = of(&|p| p.add_key(s, "position", Keyframe::vec(Time::SECOND, [50.0, 60.0, 0.0, 0.0])).unwrap());
        let apart = of(&|p| p.separate(s, "position").unwrap());
        for (o, t) in [(&moved, &apart), (&apart, &moved)] {
            let mut said: Vec<Conflict> = vec![];
            let v = value(Some(&was), Some(o), Some(t), "clip:1", "", &mut said).unwrap();
            assert_eq!((&v, said.len()), (o, 1), "{said:?}");
            let p: ParamSet = serde_json::from_value(v).unwrap();
            assert_eq!(serde_json::to_value(&p).unwrap(), *o, "read as it was written");
        }
        // one change alone is taken, and another parameter beside it
        let mut said: Vec<Conflict> = vec![];
        let mut other = apart.clone();
        other["opacity"] = json!(40);
        assert_eq!(value(Some(&was), Some(&was), Some(&apart), "", "", &mut said), Some(apart.clone()));
        let mut mine = was.clone();
        mine["rotation"] = json!(5);
        let both = value(Some(&was), Some(&mine), Some(&other), "", "", &mut said).unwrap();
        assert!(said.is_empty() && both["rotation"] == 5 && both["opacity"] == 40 && both["position"] == apart["position"]);
    }
    fn strict(p: &Project) -> Value {
        let mut v = serde_json::to_value(p).unwrap();
        v["next_id"] = Value::Null;
        v
    }
    type Edit<'a> = &'a dyn Fn(&mut Project);
    /// Both edits one after the other, then the first is taken back: what is left is the second alone.
    fn taken_back(first: Edit, second: Edit) -> std::result::Result<(Project, Project), Vec<Conflict>> {
        let (start, _, _) = film();
        let mut after = start.clone();
        first(&mut after);
        let mut now = after.clone();
        second(&mut now);
        let mut alone = start.clone();
        second(&mut alone);
        merge(&after, &now, &start).map(|p| (p, alone))
    }
    #[test]
    fn independent_edits_survive() {
        let (_, s, ids) = film();
        let opacity = |id: Id, v: f32| move |p: &mut Project| p.clip_mut(s, id).unwrap().video.set_f(crate::schemas::clip_video(), "opacity", v).unwrap();
        let name = |id: Id, n: &'static str| move |p: &mut Project| p.clip_mut(s, id).unwrap().name = n.into();
        let delete = |id: Id, ripple: bool| move |p: &mut Project| ed::remove_clips(p, s, &[id], ripple, true).unwrap();
        let trim = |id: Id, d: i64| move |p: &mut Project| { ed::trim(p, s, id, false, FrameRate::new(25, 1).from_frame(d), true, true).unwrap(); };
        let marker = |t: i64| move |p: &mut Project| { ed::add_marker(p, s, Marker { t: Time::SECOND * t, name: format!("m{t}"), ..Default::default() }).unwrap(); };
        let cases: Vec<(Box<dyn Fn(&mut Project)>, Box<dyn Fn(&mut Project)>)> = vec![
            (Box::new(opacity(ids[1], 50.0)), Box::new(opacity(ids[2], 20.0))),
            // of one clip, different members
            (Box::new(opacity(ids[1], 50.0)), Box::new(name(ids[1], "b"))),
            (Box::new(delete(ids[1], false)), Box::new(name(ids[4], "b"))),
            (Box::new(name(ids[4], "a")), Box::new(delete(ids[1], true))),
            // both move what lies behind them
            (Box::new(trim(ids[0], -10)), Box::new(trim(ids[3], -5))),
            (Box::new(trim(ids[3], -5)), Box::new(trim(ids[0], -10))),
            (Box::new(delete(ids[0], true)), Box::new(trim(ids[3], -5))),
        ];
        for (i, (a, b)) in cases.iter().enumerate() {
            let (got, want) = taken_back(a, b).unwrap_or_else(|e| panic!("{i}: {e:#?}"));
            assert_eq!(strict(&got), strict(&want), "case {i}");
        }
        // ids of things made are not the same when the other edit was never made
        let (got, want) = taken_back(&marker(3), &marker(5)).unwrap();
        let names = |p: &Project| p.seq(s).unwrap().markers.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
        assert_eq!((names(&got), names(&want)), (vec!["m5".to_string()], vec!["m5".to_string()]));
    }
    /// What an AI did to a clip on either side is said of it afterwards.
    #[test]
    fn what_an_ai_did_is_kept_of_both() {
        let (mut start, s, ids) = film();
        let did = |p: &mut Project, who: &str, what: &str| {
            p.clip_mut(s, ids[1]).unwrap().by_ai.entry(who.into()).or_default().insert(what.into());
        };
        did(&mut start, "t", "picture");
        let (mut ours, mut theirs) = (start.clone(), start.clone());
        did(&mut ours, "t", "speed");
        did(&mut theirs, "t", "colour");
        did(&mut theirs, "u", "text");
        let p = merge(&start, &ours, &theirs).unwrap();
        let want = [("t".to_string(), ["colour", "picture", "speed"].map(String::from).into()), ("u".to_string(), ["text".to_string()].into())];
        assert_eq!(p.seq(s).unwrap().clip(ids[1]).unwrap().by_ai, want.into());
    }
    #[test]
    fn what_stands_in_the_way_is_named() {
        let (_, s, ids) = film();
        let opacity = |id: Id, v: f32| move |p: &mut Project| p.clip_mut(s, id).unwrap().video.set_f(crate::schemas::clip_video(), "opacity", v).unwrap();
        let e = taken_back(&opacity(ids[1], 50.0), &opacity(ids[1], 20.0)).unwrap_err();
        assert!(e.len() == 1 && e[0].object == format!("clip:{}", ids[1]) && e[0].field.contains("opacity"), "{e:#?}");
        // something was put where the deleted clip was
        let e = taken_back(&|p| ed::remove_clips(p, s, &[ids[1]], false, true).unwrap(), &|p| {
            ed::move_clips(p, s, &[ids[5]], Time::SECOND * -8, 0, ed::PlaceMode::Overwrite, false, true).unwrap();
        })
        .unwrap_err();
        assert!(e.iter().any(|c| c.text.contains("would lie over")), "{e:#?}");
        // made, then changed by another
        let e = taken_back(&|p| { ed::split_clip(p, s, ids[2], Time::SECOND * 5, true).unwrap(); }, &|p| {
            let id = p.seq(s).unwrap().video[0].clips.iter().find(|c| !ids.contains(&c.id)).map(|c| c.id);
            if let Some(id) = id { p.clip_mut(s, id).unwrap().name = "mine".into() }
        })
        .unwrap_err();
        assert!(e.iter().any(|c| c.text.contains("changed meanwhile")), "{e:#?}");
    }
    #[test]
    fn random_edits_of_two_people_come_apart() {
        // person a works on the first three clips, person b on the others; undoing all of a in any order leaves b's work alone
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..60 {
            let (start, s, ids) = film();
            let mut states = vec![start.clone()];
            let mut of_a = vec![];
            let mut alone = start.clone();
            for k in 0..10 {
                let a = next(2) == 0;
                let id = ids[(if a { 0 } else { 3 }) + next(3) as usize];
                let (what, v) = (next(4), next(90) as f32 + 1.0 + k as f32 * 0.01);
                let f = |p: &mut Project| {
                    let Some(c) = p.seq(s).and_then(|q| q.clip(id)).cloned() else { return };
                    match what {
                        0 => p.clip_mut(s, id).unwrap().video.set_f(crate::schemas::clip_video(), "opacity", v).unwrap(),
                        1 => p.clip_mut(s, id).unwrap().name = format!("{v}"),
                        2 => p.clip_mut(s, id).unwrap().video.set_f(crate::schemas::clip_video(), "rotation", v).unwrap(),
                        _ => {
                            let d = FrameRate::new(25, 1).from_frame(-(v as i64 % 5) - 1);
                            if c.dur + d > Time::SECOND {
                                ed::trim(p, s, id, false, d, true, true).unwrap();
                            }
                        }
                    }
                };
                let mut p = states.last().unwrap().clone();
                f(&mut p);
                if a {
                    of_a.push(states.len());
                } else {
                    f(&mut alone);
                }
                states.push(p);
            }
            // latest first, as undo goes
            let mut now = states.last().unwrap().clone();
            for i in of_a.iter().rev() {
                now = merge(&states[*i], &now, &states[*i - 1]).unwrap_or_else(|e| panic!("{e:#?}"));
            }
            assert_eq!(strict(&now), strict(&alone));
        }
    }
}
