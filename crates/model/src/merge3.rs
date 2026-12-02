//! Taking one person's change out from under another's: three states of a project become one. `base` is what both started from, `ours` what is
//! there now, `theirs` what the change leads to. Undoing a step of one actor is the change from the state after the step to the state before it.
use crate::model::*;
use pn_base::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Both sides changed the same thing differently.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Conflict {
    /// Address: "clip:12", "media:3", "timeline:5", "project".
    pub object: String,
    /// Which part of it.
    pub field: String,
    pub text: String,
}
struct Ctx {
    out: Vec<Conflict>,
}
impl Ctx {
    fn add(&mut self, object: &str, field: &str, text: impl Into<String>) {
        self.out.push(Conflict { object: object.into(), field: field.into(), text: text.into() })
    }
}
/// `ours` with the change from `base` to `theirs`. Fails with everything that stands in the way; nothing is decided by itself.
pub fn merge(base: &Project, ours: &Project, theirs: &Project) -> std::result::Result<Project, Vec<Conflict>> {
    let mut c = Ctx { out: vec![] };
    let mut p = match rest(base, ours, theirs, &mut c) {
        Ok(p) => p,
        Err(e) => return Err(vec![Conflict { object: "project".into(), field: String::new(), text: format!("{e:#}") }]),
    };
    p.media = items(&base.media, &ours.media, &theirs.media, "media", &mut c, &|m: &mut MediaItem, o: &MediaItem| m.offline = o.offline).into();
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
        let s = if same(o, b) {
            t.cloned()
        } else if same(t, b) || same(o, t) {
            o.cloned()
        } else {
            match (b, o, t) {
                (Some(b), Some(o), Some(t)) => Some(Arc::new(sequence(b, o, t, &name, &mut c))),
                (_, o, _) => {
                    c.add(&name, "", if o.is_none() { "was deleted meanwhile" } else { "was changed meanwhile, and would have to be deleted" });
                    o.cloned()
                }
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
    p.next_id = base.next_id.max(ours.next_id).max(theirs.next_id);
    if !c.out.is_empty() {
        return Err(c.out);
    }
    let bad = crate::validate::validate(&p);
    let before = crate::validate::validate(ours);
    let new: Vec<Conflict> = bad.into_iter().filter(|e| !before.contains(e)).map(|e| Conflict { object: "project".into(), field: String::new(), text: e }).collect();
    if new.is_empty() { Ok(p) } else { Err(new) }
}
/// Everything but media and timelines.
fn rest(base: &Project, ours: &Project, theirs: &Project, c: &mut Ctx) -> Result<Project> {
    let strip = |p: &Project| -> Result<Value> {
        let mut v = serde_json::to_value(Project { media: Default::default(), sequences: Default::default(), ..p.clone() })?;
        if let Some(o) = v.as_object_mut() {
            // which timeline is open and where the panels are is nobody's edit
            for k in ["next_id", "ui", "active_sequence"] {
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
    if same(o, b) {
        return t.cloned();
    }
    if same(t, b) || same(o, t) {
        return o.cloned();
    }
    let (Some(b), Some(o), Some(t)) = (b, o, t) else {
        c.add(name, "", if o.is_none() { "was deleted meanwhile" } else if t.is_none() { "was changed meanwhile, and would have to be deleted" } else { "was made differently meanwhile" });
        return o.cloned();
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
        let home = if same(o, b) {
            t.cloned()
        } else if same(t, b) || same(o, t) {
            o.cloned()
        } else if let (Some(b), Some(o), Some(t)) = (b, o, t) {
            let track = if o.0 == b.0 {
                t.0
            } else if t.0 == b.0 || t.0 == o.0 {
                o.0
            } else {
                c.add(&at, "track", "was moved to another track meanwhile");
                o.0
            };
            // two edits that each moved everything behind them: both hold
            let shift = t.1.start - b.1.start;
            let moved = |c: &ClipRef, d: Time| if d.0 == 0 { c.clone() } else { Arc::new(Clip { start: c.start + d, ..(**c).clone() }) };
            let both = o.1.start != b.1.start && shift.0 != 0;
            let base = if both { moved(&b.1, o.1.start - b.1.start) } else { b.1.clone() };
            let their = if both { moved(&t.1, o.1.start - t.1.start) } else { t.1.clone() };
            let m = one(Some(&base), Some(&o.1), Some(&their), &at, c, &|_, _| {}).unwrap_or(o.1.clone());
            Some((track, if both { moved(&m, shift) } else { m }))
        } else {
            c.add(&at, "", if o.is_none() { "was deleted meanwhile" } else { "was changed meanwhile, and would have to be deleted" });
            o.cloned()
        };
        if let Some((track, clip)) = home {
            clips.entry(track).or_default().push(clip);
        }
    }
    let mut lay = |b: &[TrackRef], o: &[TrackRef], t: &[TrackRef], c: &mut Ctx| -> Vec<TrackRef> {
        let find = |l: &[TrackRef], id: Id| l.iter().find(|x| x.id == id).map(|x| Arc::new(Track { clips: vec![], ..(**x).clone() }));
        // in the order of ours; tracks of theirs where they had them
        let mut order: Vec<Id> = o.iter().map(|x| x.id).collect();
        for (i, x) in t.iter().enumerate() {
            if !order.contains(&x.id) {
                order.insert(i.min(order.len()), x.id)
            }
        }
        let mut out = vec![];
        for id in order {
            let Some(tr) = one(find(b, id).as_ref(), find(o, id).as_ref(), find(t, id).as_ref(), &format!("track:{id}"), c, &|_, _| {}) else {
                if clips.get(&id).is_some_and(|l| !l.is_empty()) {
                    c.add(&format!("track:{id}"), "", "has clips that were put there meanwhile, and would have to be deleted");
                }
                continue;
            };
            let mut l = clips.remove(&id).unwrap_or_default();
            l.sort_by_key(|x| (x.start, x.id));
            for w in l.windows(2) {
                if w[0].end() > w[1].start {
                    c.add(&format!("clip:{}", w[0].id), "start", format!("would lie over clip:{}, which is there now", w[1].id));
                }
            }
            out.push(Arc::new(Track { clips: l, ..(*tr).clone() }));
        }
        out
    };
    s.video = lay(&b.video, &o.video, &t.video, c);
    s.audio = lay(&b.audio, &o.audio, &t.audio, c);
    s.subs = lay(&b.subs, &o.subs, &t.subs, c);
    s
}
/// A JSON value: members one by one, lists of things with ids by id, everything else as a whole.
pub fn value(b: Option<&Value>, o: Option<&Value>, t: Option<&Value>, object: &str, path: &str, c: &mut impl Conflicts) -> Option<Value> {
    if o == b || o == t {
        return t.cloned();
    }
    if t == b {
        return o.cloned();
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
            Some(Value::Array(l)) => l.iter().map(|x| x.get("id").filter(|i| !i.is_null()).map(|i| (i.clone(), x.clone()))).collect(),
            _ => None,
        }
    };
    if let (Some(lb), Some(lo), Some(lt)) = (list(b), list(o), list(t)) {
        let get = |l: &[(Value, Value)], id: &Value| l.iter().find(|x| x.0 == *id).map(|x| x.1.clone());
        let mut ids: Vec<Value> = lo.iter().map(|x| x.0.clone()).collect();
        for (i, x) in lt.iter().enumerate() {
            if !ids.contains(&x.0) {
                ids.insert(i.min(ids.len()), x.0.clone())
            }
        }
        // only one side changed the order: that order counts
        let order = |l: &[(Value, Value)]| l.iter().map(|x| x.0.clone()).collect::<Vec<_>>();
        if order(&lo) == order(&lb) {
            ids = order(&lt);
        }
        let mut out = vec![];
        for id in ids {
            let (x, y, z) = (get(&lb, &id), get(&lo, &id), get(&lt, &id));
            if let Some(v) = value(x.as_ref(), y.as_ref(), z.as_ref(), object, &at(&id.to_string()), c) {
                out.push(v);
            }
        }
        return Some(Value::Array(out));
    }
    let show = |v: Option<&Value>| v.map_or("nothing".to_string(), |v| { let s = v.to_string(); if s.len() > 60 { format!("{}…", s.chars().take(60).collect::<String>()) } else { s } });
    c.conflict(object, path, format!("is {} now; it was {} and would become {}", show(o), show(b), show(t)));
    o.cloned()
}
/// Where conflicts go.
pub trait Conflicts {
    fn conflict(&mut self, object: &str, field: &str, text: String);
}
impl Conflicts for Ctx {
    fn conflict(&mut self, object: &str, field: &str, text: String) {
        self.add(object, field, text)
    }
}
impl Conflicts for Vec<Conflict> {
    fn conflict(&mut self, object: &str, field: &str, text: String) {
        self.push(Conflict { object: object.into(), field: field.into(), text })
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
