//! States of a project that were given a name (`Project::snapshots`), as they lie in its file: a chain, each the difference to the one before it, the first one whole.
//! Two sides that each have some come together here, so that a save of one who shares a film loses none of the others.
use crate::merge3::{self, Ctx};
use crate::Snapshot;
use pn_base::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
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
    let mut out: Vec<Value> = vec![];
    for s in l {
        let mut d = Value::clone(&s.state);
        let v = match out.last() {
            None => d,
            Some(l) => {
                let mut v = l.clone();
                if apply(&mut v, &mut d).is_err() {
                    break;
                }
                v
            }
        };
        if hash(&v) != s.hash {
            break;
        }
        out.push(v)
    }
    out
}
/// Each as the difference to the one before.
pub fn chain(l: Vec<(Snapshot, Value)>) -> Vec<Snapshot> {
    let mut last: Option<Value> = None;
    l.into_iter()
        .map(|(mut s, v)| {
            s.state = Arc::new(match &last {
                None => v.clone(),
                Some(l) => diff(l, &v),
            });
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
    let mut states: BTreeMap<&str, Value> = BTreeMap::new();
    for have in [more, l] {
        states.extend(have.iter().map(|s| s.uid.as_str()).zip(readable(have)))
    }
    let (mut whole, mut damaged) = (vec![], vec![]);
    for s in want {
        match states.remove(s.uid.as_str()).filter(|v| hash(v) == s.hash) {
            Some(v) => whole.push((s, v)),
            None => {
                let state = l.iter().chain(more).find(|x| x.uid == s.uid).map(|x| x.state.clone()).unwrap_or_default();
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
    let light = |l: &[Snapshot]| -> Result<Value> { Ok(Value::Array(l.iter().map(|s| serde_json::to_value(Snapshot { state: Arc::default(), ..s.clone() })).collect::<std::result::Result<_, _>>()?)) };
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
