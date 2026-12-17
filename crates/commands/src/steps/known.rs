//! By what a line of the history knows its state, and what turns one state into the next.
use super::*;
use pn_model::{MediaItem, Snapshot, said};
use std::collections::HashMap;

/// What changes of a state where it stands, or with every save, and is no part of what it is known by: where a film lies and what it is called (saved under another name it gets a number
/// of its own, and every state that undo goes to has that from then on), which timeline is looked at (that is no step), which number is given next and by whom (a save in a folder that is
/// kept in step gives itself one). A line that goes on from such a state says what they are there (`is`).
pub(super) const APART: [&str; 7] = ["name", "uuid", "minor", "next_id", "origins", "active_sequence", "ui"];

/// A project without its timelines, without its media and its states where they are said already.
pub(super) fn rest_of(p: &Project, media: bool, states: bool) -> Project {
    let media = if media { p.media.clone() } else { Default::default() };
    let snapshots = if states { p.snapshots.clone() } else { vec![] };
    Project { sequences: Default::default(), media, snapshots, ..Project::clone(p) }
}
pub(super) fn value_of_rest(p: &Project, media: bool, states: bool) -> Result<Value> {
    Ok(serde_json::to_value(rest_of(p, media, states))?)
}
/// What is said apart of it.
pub(super) fn apart_of(p: &Project) -> Result<Value> {
    let mut v = value_of_rest(p, false, false)?;
    if let Some(o) = v.as_object_mut() {
        o.retain(|k, _| APART.contains(&k.as_str()))
    }
    Ok(v)
}
/// A state and what it is recognised by, part by part: what another state shares with it is the same there (a film of 10,000 clips in 100 timelines has
/// hardly anything else after an edit). A timeline that is not read is none for it (`Timelines::said`).
pub(super) struct Known {
    pub p: ProjectRef,
    media: Arc<(HashMap<Id, u64>, u64)>,
    pub timelines: HashMap<Id, u64>,
    /// What each of its states holds (`Snapshot::state`).
    states: Vec<u64>,
    pub all: u64,
}
impl Known {
    /// Of all its media.
    pub fn media(&self) -> u64 {
        self.media.1
    }
    pub fn of(p: ProjectRef, before: Option<&Known>) -> Result<Known> {
        let media = match before.filter(|b| b.p.media.same(&p.media)) {
            Some(b) => b.media.clone(),
            None => {
                let same = |id: &Id, m: &Arc<MediaItem>| before.filter(|b| b.p.media.get(id).is_some_and(|o| Arc::ptr_eq(o, m))).and_then(|b| b.media.0.get(id).copied());
                let each = p.media.iter().map(|(id, m)| Ok((*id, same(id, m).map_or_else(|| said::of(&**m), Ok)?))).collect::<Result<HashMap<_, _>>>()?;
                let all = said::together(p.media.keys().flat_map(|id| [*id, each[id]]));
                Arc::new((each, all))
            }
        };
        let of = |id: &Id| before.filter(|b| b.p.sequences.same(id, &p.sequences)).and_then(|b| b.timelines.get(id).copied()).or_else(|| p.sequences.said(id)).unwrap_or(0);
        let timelines: HashMap<Id, u64> = p.sequences.all_keys().map(|id| (*id, of(id))).collect();
        let there = |s: &Snapshot| before.and_then(|b| b.p.snapshots.iter().position(|o| o.state.same(&s.state)).and_then(|i| b.states.get(i).copied()));
        let states = p.snapshots.iter().map(|s| Ok(there(s).map_or_else(|| said::of(&s.state), Ok)?)).collect::<Result<Vec<_>>>()?;
        let lights = p.snapshots.iter().map(|s| Ok(said::of_but(s, &["state"])?)).collect::<Result<Vec<_>>>()?;
        let rest = said::of_but(&rest_of(&p, false, false), &APART)?;
        let all = [rest, media.1].into_iter().chain(p.sequences.all_keys().flat_map(|id| [*id, timelines[id]])).chain(lights).chain(states.iter().copied());
        let all = said::together(all);
        Ok(Known { p, media, timelines, states, all })
    }
}
/// What turns one state into the next (`named::diff` of them as values): only what they do not share is made a value for it.
pub(super) fn between(a: &Project, b: &Project) -> Result<Value> {
    let media = !a.media.same(&b.media);
    let mut d = match diff(&value_of_rest(a, media, false)?, &value_of_rest(b, media, false)?) {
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
    match states(&a.snapshots, &b.snapshots)? {
        Some(_) if b.snapshots.is_empty() => d["x"].as_array_mut().context("not a difference")?.push(json!("snapshots")),
        Some(x) => d["o"]["snapshots"] = x,
        None => {}
    }
    let nothing = d["o"].as_object().is_some_and(|o| o.is_empty()) && d["x"].as_array().is_some_and(|x| x.is_empty());
    Ok(if nothing { Value::Null } else { d })
}
/// The same of their states, which may be large: what is one object in both is neither compared nor made a value. None: nothing has changed.
fn states(a: &[Snapshot], b: &[Snapshot]) -> Result<Option<Value>> {
    let light = |s: &Snapshot| Snapshot { state: Default::default(), ..s.clone() };
    let same = |x: &Snapshot, y: &Snapshot| {
        let Snapshot { uid, name, note, author, at, hash, state } = x;
        (uid, name, note, author, at) == (&y.uid, &y.name, &y.note, &y.author, &y.at) && *hash == y.hash && *state == y.state
    };
    let head = a.iter().zip(b).take_while(|(a, b)| same(a, b)).count();
    if head == a.len() && head == b.len() {
        return Ok(None);
    }
    if a.is_empty() || b.is_empty() {
        return Ok(Some(json!({"r": serde_json::to_value(b)?})));
    }
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(a, b)| same(a, b)).count();
    let (m, n) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    if m.len() != n.len() {
        return Ok(Some(json!({"s": [head, m.len(), serde_json::to_value(n)?]})));
    }
    let mut each = vec![];
    for (i, (x, y)) in m.iter().zip(n).enumerate() {
        let mut d = match diff(&serde_json::to_value(light(x))?, &serde_json::to_value(light(y))?) {
            Value::Null => json!({"o": {}, "x": []}),
            d => d,
        };
        if x.state != y.state {
            d["o"]["state"] = diff(&x.state, &y.state)
        }
        if d["o"].as_object().is_some_and(|o| !o.is_empty()) || d["x"].as_array().is_some_and(|x| !x.is_empty()) {
            each.push(json!([head + i, d]))
        }
    }
    Ok(Some(json!({"a": each})))
}
/// A line with a whole state (`full`): its timelines are written one after the other, those that are not read of what is read apart.
pub(super) fn line_of(mut o: Value, p: &Project) -> Result<String> {
    let hole = new_uuid();
    o["full"] = value_of_rest(p, true, true)?;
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
