//! States of a project that were given a name (`Project::snapshots`), as they lie in its file: a chain, each the difference to the one before it, the first one whole.
//! Two sides that each have some come together here, so that a save of one who shares a film loses none of the others.
use crate::merge3::{self, Ctx};
use crate::places::{Rule, Rules};
use crate::states::{NamedState, StateHash};
use crate::{MediaItem, Pictures, Project, Snapshot};
use pn_base::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

/// What turns `a` into `b`; Null = nothing.
pub fn diff(a: &Value, b: &Value) -> Value {
    match (a, b) {
        _ if a == b => Value::Null,
        (Value::Object(x), Value::Object(y)) => {
            let mut o = Map::new();
            for (k, v) in y {
                let d = match x.get(k) {
                    Some(old) => diff(old, v),
                    None => json!({"r": v}),
                };
                if !d.is_null() {
                    o.insert(k.clone(), d);
                }
            }
            let gone: Vec<&String> = x.keys().filter(|k| !y.contains_key(*k)).collect();
            json!({"o": o, "x": gone})
        }
        (Value::Array(x), Value::Array(y)) => {
            let head = x.iter().zip(y).take_while(|(a, b)| a == b).count();
            let tail = x[head..].iter().rev().zip(y[head..].iter().rev()).take_while(|(a, b)| a == b).count();
            let (m, n) = (&x[head..x.len() - tail], &y[head..y.len() - tail]);
            if m.len() == n.len() {
                let d: Vec<Value> = m
                    .iter()
                    .zip(n)
                    .enumerate()
                    .map(|(i, (a, b))| (i, diff(a, b)))
                    .filter(|d| !d.1.is_null())
                    .map(|(i, d)| json!([head + i, d]))
                    .collect();
                return json!({"a": d});
            }
            json!({"s": [head, m.len(), n]})
        }
        _ => json!({"r": b}),
    }
}
pub fn apply(v: &mut Value, d: &mut Value) -> Result<()> {
    if d.is_null() {
        return Ok(());
    }
    let d = d.as_object_mut().context("not a difference")?;
    if let Some(r) = d.remove("r") {
        *v = r;
    } else if let Some(Value::Object(o)) = d.get_mut("o") {
        let m = v.as_object_mut().context("not an object")?;
        for (k, x) in o.iter_mut() {
            apply(m.entry(k.clone()).or_insert(Value::Null), x)?;
        }
        for k in d["x"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            m.shift_remove(k);
        }
    } else if let Some(Value::Array(a)) = d.get_mut("a") {
        let l = v.as_array_mut().context("not a list")?;
        for x in a {
            let i = x[0].as_u64().context("no index")? as usize;
            apply(l.get_mut(i).context("index out of range")?, &mut x[1])?;
        }
    } else if let Some(s) = d.get_mut("s") {
        let l = v.as_array_mut().context("not a list")?;
        let (at, n) = (s[0].as_u64().context("no index")? as usize, s[1].as_u64().context("no count")? as usize);
        ensure!(at + n <= l.len(), "splice out of range");
        let new = s[2].as_array_mut().map(std::mem::take).unwrap_or_default();
        l.splice(at..at + n, new);
    }
    Ok(())
}
/// What a state is recognised by, whatever the order of its fields: a difference that is applied puts a new one at the end.
pub fn hash(v: &Value) -> String {
    fn walk(v: &Value, h: u64) -> u64 {
        match v {
            Value::Object(o) => {
                let mut keys: Vec<&String> = o.keys().collect();
                keys.sort_unstable();
                keys.into_iter().fold(hash64(b"{", h), |h, k| walk(&o[k], hash64(k.as_bytes(), h)))
            }
            Value::Array(a) => a.iter().fold(hash64(format!("[{}", a.len()).as_bytes(), h), |h, x| walk(x, h)),
            x => hash64(x.to_string().as_bytes(), h),
        }
    }
    format!("{:016x}", walk(v, 0))
}
/// What they hold, from the first one on, as far as they can be read: what lies behind one that is damaged cannot be.
pub fn readable(l: &[Snapshot]) -> Vec<Value> {
    each(l).into_iter().map_while(|v| v).collect()
}
/// What each of them holds; None: it cannot be read. Behind one that is damaged only those can be that do not rest on it (`alone_of`).
pub fn each(l: &[Snapshot]) -> Vec<Option<Value>> {
    let mut out = Vec::with_capacity(l.len());
    read(l, |v| out.push(v.cloned()));
    out
}
/// One after the other, and what the last of them holds.
fn read(l: &[Snapshot], mut f: impl FnMut(Option<&Value>)) -> Option<Value> {
    let mut v = None;
    for (i, s) in l.iter().enumerate() {
        v = behind(v, i == 0, s);
        f(v.as_ref())
    }
    v
}
/// What one holds, whose one before it holds `v`.
fn behind(v: Option<Value>, first: bool, s: &Snapshot) -> Option<Value> {
    let mut d = Value::clone(&s.state);
    let v = match (alone_of(&mut d), v) {
        (Some(v), _) => v,
        (None, _) if first => d,
        (None, v) => {
            let mut v = v?;
            apply(&mut v, &mut d).ok()?;
            v
        }
    };
    (hash(&v) == *s.hash).then_some(v)
}
/// A difference that is all of a state, whatever was before it.
pub(crate) fn alone(v: Value) -> Value {
    json!({"r": v})
}
fn alone_of(d: &mut Value) -> Option<Value> {
    d.as_object_mut().filter(|o| o.len() == 1)?.get_mut("r").map(Value::take)
}
/// What the last one holds; None: there is none, or it cannot be read.
pub fn last(l: &[Snapshot]) -> Option<Value> {
    read(l, |_| {})
}
/// Those of `l` without the one at `i`. Only the one behind it is made anew, as the difference to the one before: all others are what they are. None: that one cannot be read.
pub fn without(l: &[Snapshot], i: usize) -> Option<Vec<Snapshot>> {
    let mut out = l.to_vec();
    out.remove(i);
    if let Some(s) = out.get_mut(i) {
        let (mut before, mut k) = (None, 0);
        let next = read(&l[..i + 2], |v| {
            k += 1;
            if k == i {
                before = v.cloned()
            }
        })?;
        s.state = match before {
            _ if i == 0 => next,
            Some(b) => diff(&b, &next),
            None => alone(next),
        }
        .into()
    }
    Some(out)
}
/// Those of `l` with the last one of `from`, which is `l` as it was and that one behind it.
pub fn with_last(l: &[Snapshot], from: &[Snapshot]) -> Vec<Snapshot> {
    let Some((new, before)) = from.split_last() else { return l.to_vec() };
    let want: Vec<Snapshot> = l.iter().chain([new]).cloned().collect();
    if l.len() == before.len() && l.iter().zip(before).all(|(a, b)| a.state.same(&b.state)) { want } else { made_of(want, l, from) }
}
/// Those that can be read, each as the difference to the one before, and those that cannot.
pub fn sorted_out(l: &[Snapshot]) -> (Vec<Snapshot>, Vec<Snapshot>) {
    let (mut whole, mut damaged) = (vec![], vec![]);
    for (s, v) in l.iter().cloned().zip(each(l)) {
        match v {
            Some(v) => whole.push((s, v)),
            None => damaged.push(s),
        }
    }
    (chain(whole), damaged)
}
/// Each as the difference to the one before.
pub fn chain(l: Vec<(Snapshot, Value)>) -> Vec<Snapshot> {
    let mut last: Option<Value> = None;
    l.into_iter()
        .map(|(mut s, v)| {
            s.state = match &last {
                None => v.clone(),
                Some(l) => diff(l, &v),
            }
            .into();
            last = Some(v);
            s
        })
        .collect()
}
/// Those of `l` with these names and notes, in this order, and those of `more` that `l` does not have. What cannot be read stays as it is, behind all others (there it
/// is in nobody's way).
fn made_of(want: Vec<Snapshot>, l: &[Snapshot], more: &[Snapshot]) -> Vec<Snapshot> {
    for have in [l, more] {
        // (as it lies there: nothing is written anew)
        if want.len() == have.len() && want.iter().zip(have).all(|(w, h)| (&w.uid, &w.hash) == (&h.uid, &h.hash)) {
            return want.into_iter().zip(have).map(|(w, h)| Snapshot { state: h.state.clone(), ..w }).collect();
        }
    }
    // (one of them may be another one on either side: its files lie elsewhere since, `stay`)
    let mut states: BTreeMap<(String, StateHash), Value> = BTreeMap::new();
    for have in [more, l] {
        states.extend(have.iter().zip(each(have)).filter_map(|(s, v)| Some(((s.uid.clone(), s.hash.clone()), v?))))
    }
    let (mut whole, mut damaged) = (vec![], vec![]);
    for s in want {
        match states.remove(&(s.uid.clone(), s.hash.clone())) {
            Some(v) => whole.push((s, v)),
            None => {
                let all = || l.iter().chain(more).filter(|x| x.uid == s.uid);
                let state = all().find(|x| x.hash == s.hash).or_else(|| all().next()).map(|x| x.state.clone()).unwrap_or_default();
                damaged.push(Snapshot { state, ..s })
            }
        }
    }
    let mut out = chain(whole);
    out.extend(damaged);
    out
}
/// `theirs`, written by somebody who does not bring them together (a version before, an older copy): that one of `base` is missing in it says nothing.
pub(crate) fn lent(theirs: &[Snapshot], base: &[Snapshot]) -> Vec<Snapshot> {
    let has = |u: &str| theirs.iter().any(|s| s.uid == u);
    if base.iter().all(|s| has(&s.uid)) {
        return theirs.to_vec();
    }
    let mut all: Vec<Snapshot> = base.iter().filter(|s| !has(&s.uid)).chain(theirs).cloned().collect();
    all.sort_by_key(|s| s.at);
    made_of(all, theirs, base)
}
/// What becomes of them: new ones of both sides, the names and notes that one of them gave, without those that one of them removed.
pub(crate) fn join(base: &[Snapshot], ours: &[Snapshot], theirs: &[Snapshot], c: &mut Ctx) -> Result<Vec<Snapshot>> {
    if ours == theirs || theirs == base {
        return Ok(ours.to_vec());
    }
    // (all but what they hold)
    let light = |l: &[Snapshot]| -> Result<Value> { Ok(Value::Array(l.iter().map(|s| serde_json::to_value(Snapshot { state: NamedState::default(), ..s.clone() })).collect::<std::result::Result<_, _>>()?)) };
    let v = merge3::value(Some(&light(base)?), Some(&light(ours)?), Some(&light(theirs)?), "project", "snapshots", c).unwrap_or(json!([]));
    let mut want: Vec<Snapshot> = serde_json::from_value(v).context("the merged snapshots cannot be read")?;
    let had: BTreeSet<&str> = base.iter().map(|s| s.uid.as_str()).collect();
    if want.iter().any(|s| !had.contains(s.uid.as_str())) {
        want.sort_by_key(|s| s.at)
    }
    // two of one name are told apart: who had it keeps it
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let (old, new): (Vec<usize>, Vec<usize>) = (0..want.len()).partition(|i| had.contains(want[*i].uid.as_str()));
    for i in old.into_iter().chain(new) {
        let name = want[i].name.clone();
        let mut n = 2;
        while !seen.insert(want[i].name.clone()) {
            want[i].name = format!("{name} {n}");
            n += 1
        }
    }
    Ok(made_of(want, theirs, ours))
}
/// What a state holds: the film without its states, its way home and what belongs to the session.
pub fn content(p: &Project) -> Result<Value> {
    Ok(bare(crate::serialize::project_value(p)?))
}
fn bare(mut v: Value) -> Value {
    if let Some(o) = v.as_object_mut() {
        for k in ["snapshots", "handoffs", "ui"] {
            o.shift_remove(k);
        }
    }
    v
}
/// The folder that the film lies in.
fn folder(p: &Project) -> Option<&Path> {
    Path::new(&p.path).parent().filter(|_| !p.path.is_empty())
}
/// The same as it is kept in the film: what lies with that is named from there too, as in its file, so that it is found again where the folder has moved to.
pub fn kept(p: &Project) -> Result<Value> {
    // (timelines that are not read are read apart for it, and stay unread in the film)
    let sequences = if p.sequences.unread() > 0 { p.sequences.detached() } else { p.sequences.clone() };
    let p = &Project { sequences, snapshots: vec![], ..p.clone() };
    Ok(bare(crate::serialize::value_at(p, folder(p))?))
}
/// The film that a state of `p` holds (`readable`), with what it names where that is now.
pub fn film(p: &Project, mut v: Value) -> Result<Project> {
    v["format"] = json!("pounce");
    // (in an archive a state names its files from where the film lies)
    let mut q = crate::serialize::project_from_str(&v.to_string(), folder(p))?;
    as_here(p, &mut q);
    Ok(q)
}
/// The same of all of them, those that can be read.
pub fn films(p: &Project) -> Vec<Result<Project>> {
    each(&p.snapshots).into_iter().flatten().map(|v| film(p, v)).collect()
}
/// A state names its files where they lay when it was kept. What is not there any more lies where the film has the same recording now, or beside others of its folder that the film has found elsewhere.
fn as_here(p: &Project, q: &mut Project) {
    let same = |a: &MediaItem, b: &MediaItem| match (a.imported().fingerprint, b.imported().fingerprint) {
        (0, _) | (_, 0) => file_name(&a.path) == file_name(&b.path),
        (x, y) => x == y,
    };
    // (of a run of pictures that was moved some may have stayed, for something else that uses them: it lies where more of it is)
    let missing = |m: &MediaItem, o: &MediaItem| if matches!(m.pictures(), Pictures::Run { .. }) { m.lie_there() < o.lie_there() } else { !m.lies_there() && o.lies_there() };
    let found: Vec<(Id, String, String)> = q
        .media
        .values()
        .filter_map(|m| p.media.get(&m.id).filter(|o| o.path != m.path && same(o, m) && missing(m, o)).map(|o| (m.id, m.path.clone(), o.path.clone())))
        .collect();
    let mut moved: BTreeMap<String, String> = BTreeMap::new();
    for (_, old, new) in &found {
        if let Some((a, b)) = went(old, new) {
            moved.entry(a).or_insert(b);
        }
    }
    let rules = Rules { map: moved.into_iter().map(|(from, to)| Rule { from, to }).collect() };
    for (id, _, new) in found {
        let proxy = p.media.get(&id).map(|o| o.proxy_path.clone()).filter(|x| !x.is_empty() && Path::new(x).exists());
        if let Ok(m) = q.media_mut(id) {
            m.path = new;
            if !Path::new(&m.proxy_path).exists()
                && let Some(x) = proxy
            {
                m.proxy_path = x
            }
        }
    }
    if !rules.is_empty() {
        // (what has the name of a recording there may be another one: a part of it that was cut out)
        let pool: Vec<Arc<MediaItem>> = q.media.values().filter(|m| !m.lies_there()).cloned().collect();
        let other = |s: &str, at: &str| pool.iter().any(|m| m.path == s && crate::beside::is(m, Path::new(at)) == Some(false));
        crate::places::rename(q, |k, s| if k.read() && !crate::places::there(k, s) { rules.find(k, s).filter(|at| k != crate::places::Place::Media || !other(s, at)) } else { None });
    }
    for m in q.media.values_mut() {
        let there = m.lies_there();
        if m.offline == there {
            Arc::make_mut(m).offline = !there
        }
    }
}
/// Recordings of the film are somewhere else from now on, or of some the film has only a part: whatever state has one of them has it where all of it lies. (Later nobody could say where that is.)
/// `lie`: by the number of an item, where the film has it at this moment, and where that file lies from now on.
pub fn stay(p: &mut Project, lie: &BTreeMap<Id, (String, String)>) {
    if p.snapshots.is_empty() || lie.is_empty() {
        return;
    }
    let base = folder(p).map(Path::to_path_buf);
    let mut any = false;
    let mut values = each(&p.snapshots);
    for v in values.iter_mut().flatten() {
        let has = |v: &Value, id: &Id| v["media"].get(id.to_string()).is_some();
        if !lie.keys().any(|id| has(v, id)) {
            continue;
        }
        let Ok(f) = film(p, v.clone()) else { continue };
        for (id, (was, now)) in lie.iter().filter(|x| f.media.get(x.0).is_some_and(|m| m.path == x.1.0)) {
            let Some(o) = v["media"].get_mut(id.to_string()).and_then(Value::as_object_mut) else { continue };
            // (it finds it there by itself)
            if was == now && o.get("path").and_then(Value::as_str) == Some(now) {
                continue;
            }
            o.insert("path".into(), json!(now));
            match base.as_ref().and_then(|b| crate::places::relative(b, Path::new(now))) {
                Some(r) => _ = o.insert("rel".into(), json!(r)),
                None => _ = o.shift_remove("rel"),
            }
            any = true
        }
    }
    if any {
        let (whole, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut p.snapshots).into_iter().zip(values).partition(|x| x.1.is_some());
        p.snapshots = chain(whole.into_iter().filter_map(|(s, v)| { let v = v?; Some((Snapshot { hash: hash(&v).into(), ..s }, v)) }).collect());
        p.snapshots.extend(rest.into_iter().map(|x| x.0))
    }
}
/// The folder that something went from and the one that it went to: the first in which both places differ, from behind.
fn went(old: &str, new: &str) -> Option<(String, String)> {
    let (mut a, mut b) = (Path::new(old).parent()?, Path::new(new).parent()?);
    while let (Some(x), Some(y)) = (a.file_name(), b.file_name()) {
        if x != y {
            break;
        }
        (a, b) = (a.parent()?, b.parent()?)
    }
    let root = |p: &Path| p.parent().is_none();
    (!root(a) && !root(b) && a != b && a.is_absolute()).then(|| (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned()))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// One who shares a film has moved media, so that a state of it names its files elsewhere (`stay`); another one has made a state meanwhile: both are there and can be read.
    #[test]
    fn a_state_that_names_its_files_elsewhere() {
        let one = |uid: &str, at: u64, v: &Value| (Snapshot { uid: uid.into(), name: uid.into(), at, hash: hash(v).into(), ..Default::default() }, v.clone());
        let (a, b) = (json!({"media": {"7": {"path": "/old/B.mp4"}}, "n": 1}), json!({"media": {"7": {"path": "/new/B.mp4"}}, "n": 1}));
        let c = json!({"media": {"7": {"path": "/old/B.mp4"}}, "n": 2});
        let (ours, theirs) = (chain(vec![one("a", 1, &b)]), chain(vec![one("a", 1, &a), one("c", 2, &c)]));
        let want: Vec<Snapshot> = [&ours[0], &theirs[1]].map(|s| Snapshot { state: NamedState::default(), ..s.clone() }).into();
        for (l, more) in [(&theirs, &ours), (&ours, &theirs)] {
            let v = made_of(want.clone(), l, more);
            assert_eq!(readable(&v), [b.clone(), c.clone()]);
        }
    }
}
