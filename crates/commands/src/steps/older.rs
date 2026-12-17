//! Lines that versions before wrote. They knew a state by its text: 0.19.0 each line (`k`), the ones before it what the last of them leads to (`h`). In that text are the number of the film, which a
//! state changes where it stands when it is undone to after "Save As", the timeline that is looked at, which changes so too, and the fields of its named states in the order in which they were
//! made: of a line that is put together again they are what they were before. So what is written there and what comes of it do not say the same, and 0.19.0 brought none of the steps back.
//! Here it is asked whether they would if just that were otherwise, and then it is put right.
use super::back::Chain;
use super::known::Known;
use super::*;
use pn_model::{Snapshot, named};
use std::collections::HashMap;

/// What versions up to 0.18.0 know a state by: all of it as values.
pub(super) fn known_before(p: &Project) -> Result<u64> {
    let v = serde_json::to_value(Project { sequences: p.sequences.detached(), ..p.clone() })?;
    let said = v.as_object().into_iter().flatten().filter(|(k, _)| *k != "name");
    Ok(said.fold(0, |h, (k, x)| hash64(x.to_string().as_bytes(), hash64(k.as_bytes(), h))))
}
/// A text as 0.19.0 made it of the same: what a node covers was said by its name alone there (`Node::hides`, which is given to it when it is read and stands right behind the name).
fn then(text: String) -> String {
    const HIDES: &str = ",\"hides\":\"";
    if !text.contains(HIDES) {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut parts = text.split(HIDES);
    out += parts.next().unwrap_or_default();
    for p in parts {
        let mut escaped = false;
        let end = p.bytes().position(|c| { let ends = c == b'"' && !escaped; escaped = c == b'\\' && !escaped; ends }).unwrap_or(p.len());
        let (what, rest) = p.split_at(end);
        // (where the name says the same: one that was named otherwise since has it of this version)
        if out.ends_with(&format!("\"label\":\"{}{what}\"", pn_model::edit::COVER)) {
            out += rest.strip_prefix('"').unwrap_or(rest)
        } else {
            out += HIDES;
            out += p
        }
    }
    out
}
/// After so many lines that nothing explains no more is tried for the next ones than what is quick.
const TIRED: usize = 3;
/// States as 0.19.0 knew them: the texts that are the same in many of them are made once.
#[derive(Default)]
pub(super) struct Texts {
    /// Of media and of timelines, by what they are known by now.
    media: HashMap<u64, u64>,
    timelines: HashMap<(Id, u64), u64>,
    states: Option<(Vec<Snapshot>, String)>,
    /// The numbers that the film has had.
    uuids: Vec<String>,
    unexplained: usize,
}
/// A state in pieces: what it begins with, its fields, its timelines.
struct Pieces {
    media: u64,
    fields: Vec<(String, String)>,
    timelines: Vec<(Id, u64)>,
}
impl Pieces {
    /// What it is known by, where these fields say something else.
    fn all(&self, but: &[(&str, &str)]) -> u64 {
        let mut h = hash64(&self.media.to_le_bytes(), 0);
        for (k, x) in &self.fields {
            let x = but.iter().find(|b| b.0 == k).map_or(&**x, |b| b.1);
            h = hash64(x.as_bytes(), hash64(k.as_bytes(), h))
        }
        self.timelines.iter().fold(h, |h, (id, t)| hash64(&t.to_le_bytes(), hash64(&id.to_le_bytes(), h)))
    }
}
impl Texts {
    /// The numbers of the film that lines speak of, and the one that it has.
    pub fn new(lines: &[kept::Line], p: &Project) -> Texts {
        let mut uuids = vec![p.uuid.clone()];
        for u in lines.iter().flat_map(|l| [&l.v["full"]["uuid"], &l.v["d"]["o"]["uuid"]["r"]]).filter_map(Value::as_str) {
            if !uuids.iter().any(|x| x == u) {
                uuids.push(u.into())
            }
        }
        Texts { uuids, ..Default::default() }
    }
    fn pieces(&mut self, k: &Known) -> Result<Pieces> {
        let p = &k.p;
        let media = match self.media.get(&k.media()) {
            Some(m) => *m,
            None => {
                let m = hash64(then(serde_json::to_string(&p.media)?).as_bytes(), 0);
                self.media.insert(k.media(), m);
                m
            }
        };
        let mut timelines = vec![];
        for id in p.sequences.all_keys() {
            let key = (*id, k.timelines.get(id).copied().unwrap_or(0));
            let t = match self.timelines.get(&key) {
                Some(t) => *t,
                None => {
                    let t = hash64(then(p.sequences.apart(id, |s| serde_json::to_string(s).unwrap_or_default()).unwrap_or_default()).as_bytes(), 0);
                    self.timelines.insert(key, t);
                    t
                }
            };
            timelines.push((*id, t))
        }
        let v = serde_json::to_value(Project { snapshots: p.snapshots.iter().map(|s| Snapshot { state: Default::default(), ..s.clone() }).collect(), ..known::rest_of(p, false, false) })?;
        let mut fields = vec![];
        for (f, x) in v.as_object().into_iter().flatten().filter(|(f, _)| !matches!(f.as_str(), "name" | "media" | "sequences")) {
            fields.push((f.clone(), if f == "snapshots" { self.text_of(&p.snapshots)? } else { then(x.to_string()) }))
        }
        Ok(Pieces { media, fields, timelines })
    }
    fn text_of(&mut self, l: &[Snapshot]) -> Result<String> {
        let same = |a: &Snapshot, b: &Snapshot| (&a.uid, &a.name, &a.note, &a.author, a.at) == (&b.uid, &b.name, &b.note, &b.author, b.at) && a.hash == b.hash && a.state.same(&b.state);
        if let Some((_, t)) = self.states.as_ref().filter(|s| s.0.len() == l.len() && s.0.iter().zip(l).all(|(a, b)| same(a, b))) {
            return Ok(t.clone());
        }
        let t = serde_json::to_value(l)?.to_string();
        self.states = Some((l.to_vec(), t.clone()));
        Ok(t)
    }
    /// What 0.19.0 would know this state by.
    pub fn of(&mut self, k: &Known) -> Result<u64> {
        Ok(self.pieces(k)?.all(&[]))
    }
    /// The state that the lines lead to is the one that was written, or would be where what changed in its place is as it was then: it is that from now on.
    pub fn is(&mut self, want: u64, chain: &mut Chain) -> Result<bool> {
        let known = chain.typed()?;
        let (p, mut pieces) = (known.p.clone(), self.pieces(known)?);
        if pieces.all(&[]) == want {
            return Ok(true);
        }
        let uuids: Vec<(String, String)> = self.uuids.iter().filter(|u| **u != p.uuid).map(|u| (u.clone(), json!(u).to_string())).collect();
        if let Some((u, _)) = uuids.iter().find(|u| pieces.all(&[("uuid", &u.1)]) == want) {
            chain.put(u, p.active_sequence, None)?;
            return Ok(true);
        }
        if self.unexplained >= TIRED {
            return Ok(false);
        }
        // the states as they were made anew when one of them was removed: of what those before it held, and behind them what has come with the same step; or of what they hold now
        let mut orders: Vec<Option<Vec<Snapshot>>> = vec![None];
        let anew = |of: &[Snapshot]| -> Option<Vec<Snapshot>> {
            let values = named::readable(of);
            let held = |s: &Snapshot| of.iter().position(|o| o.uid == s.uid && o.hash == s.hash).map(|i| values.get(i).cloned());
            let (stay, new): (Vec<_>, Vec<_>) = p.snapshots.iter().map(|s| (s.clone(), held(s))).partition(|x| x.1.is_some());
            let stay = stay.into_iter().map(|(s, v)| Some((s, v??))).collect::<Option<Vec<_>>>()?;
            Some(named::chain(stay).into_iter().chain(new.into_iter().map(|x| x.0)).collect())
        };
        if !p.snapshots.is_empty() {
            orders.extend([anew(&chain.were), anew(&p.snapshots)].into_iter().flatten().map(Some))
        }
        let own = (p.uuid.clone(), json!(p.uuid).to_string());
        let at: Vec<(Id, String)> = [p.active_sequence].into_iter().chain(p.sequences.all_keys().copied().filter(|id| *id != p.active_sequence)).map(|id| (id, id.to_string())).collect();
        // (first what is more likely, and for that nothing is made again)
        for looked in [&at[..1], &at[1..]] {
            for l in &orders {
                if let Some(l) = l {
                    let t = self.text_of(l)?;
                    pieces.fields.iter_mut().filter(|f| f.0 == "snapshots").for_each(|f| f.1 = t.clone())
                } else {
                    let t = self.text_of(&p.snapshots)?;
                    pieces.fields.iter_mut().filter(|f| f.0 == "snapshots").for_each(|f| f.1 = t.clone())
                }
                for (u, ut) in [&own].into_iter().chain(&uuids) {
                    for (id, t) in looked {
                        if pieces.all(&[("uuid", ut), ("active_sequence", t)]) == want {
                            chain.put(u, *id, l.clone())?;
                            return Ok(true);
                        }
                    }
                }
            }
        }
        self.unexplained += 1;
        Ok(false)
    }
}
