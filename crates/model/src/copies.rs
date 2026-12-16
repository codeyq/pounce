//! What is copied names who made it (ai-provenance): a look, a node, an effect or the attributes of a clip that an agent made, put onto another clip by
//! whomever, are that agent's there too. It is said where values are copied, not by each command: whatever gives a copy of a node or an effect a number of
//! its own says what it is a copy of (`of`), whatever puts attributes of one clip onto another says whose they were (`onto`). When the step is noted
//! (`by_ai::note`) what stands behind the old number is looked up once, and who made it stands behind the new one. A copy of a whole clip carries what is
//! noted of it by itself.
//!
//! A still keeps who made the colour of the clip it was grabbed from, as that clip was then (`STILL`, on the project): it outlives the clip.
use crate::by_ai::{ByAi, DEFAULT};
use crate::model::*;
use crate::params::ParamSet;
use pn_base::Id;
use std::cell::RefCell;
use std::collections::BTreeMap;

thread_local! {
    static PARTS: RefCell<Vec<(Id, Id)>> = const { RefCell::new(vec![]) };
    static ONTO: RefCell<Vec<(ByAi, Id)>> = const { RefCell::new(vec![]) };
}
/// A node or an effect `to` has what `from` has, whole or in part. (The same number: it went to another place.)
pub fn of(from: Id, to: Id) {
    if from != 0 && to != 0 {
        PARTS.with_borrow_mut(|p| p.push((from, to)))
    }
}
/// The clip `to` has attributes of a clip of which `by` is noted.
pub fn onto(by: &ByAi, to: Id) {
    if !by.is_empty() {
        ONTO.with_borrow_mut(|o| o.push((by.clone(), to)))
    }
}
/// How much is said so far, and back to it: what was said of a step that was never made is forgotten.
pub(crate) fn mark() -> (usize, usize) {
    (PARTS.with_borrow(Vec::len), ONTO.with_borrow(Vec::len))
}
pub(crate) fn forget(m: (usize, usize)) {
    PARTS.with_borrow_mut(|p| p.truncate(m.0));
    ONTO.with_borrow_mut(|o| o.truncate(m.1))
}
/// What attributes of a clip are of what is noted of it. (Not how it is cut, nor what it is called.)
pub const TAKEN: [&str; 6] = ["speed", "picture", "colour", "effects", "text", "sound"];
/// What is noted on the project of a still: `STILL` and its id, for who made its colour. It is in no film by itself (`by_ai::DEFAULT`).
const STILL: &str = "still:";

#[derive(Clone, Copy, PartialEq)]
enum At {
    Clip(Id, Id),
    Track(Id, Id),
    Timeline(Id),
    Group(Id),
    /// A version of the grade of a medium, by its place.
    Medium(Id, usize),
    Still(Id),
}
#[derive(Clone, Copy)]
enum Part<'a> {
    Node(&'a Node),
    Fx(&'a Effect, &'static str),
}
impl Part<'_> {
    fn id(&self) -> Id {
        match self {
            Part::Node(n) => n.id,
            Part::Fx(e, _) => e.id,
        }
    }
    /// What of `by_ai::KINDS` it is.
    fn kind(&self) -> &'static str {
        match self {
            Part::Node(_) => "colour",
            Part::Fx(_, k) => k,
        }
    }
    /// The one can be a copy of the other, whole or in part: numbers that came with a file or from another project say nothing. A node that does nothing
    /// is nobody's.
    fn like(&self, o: &Part) -> bool {
        match (self, o) {
            (Part::Node(a), Part::Node(b)) => {
                a.kind == b.kind
                    && a.fx == b.fx
                    && (!a.fx.is_empty()
                        || some_same(&a.params, &b.params)
                        || a.curves == b.curves && a.curves != Curves::default()
                        || a.lut == b.lut && !a.lut.is_empty()
                        || a.warp == b.warp && !a.warp.is_empty()
                        || !a.windows.is_empty() && !b.windows.is_empty())
            }
            (Part::Fx(a, _), Part::Fx(b, _)) => a.kind == b.kind && (a.params == b.params || some_same(&a.params, &b.params)),
            _ => false,
        }
    }
    fn same(&self, o: &Part) -> bool {
        match (self, o) {
            (Part::Node(a), Part::Node(b)) => (&a.params, &a.curves, &a.lut) == (&b.params, &b.curves, &b.lut),
            (Part::Fx(a, _), Part::Fx(b, _)) => a.params == b.params,
            _ => false,
        }
    }
}
fn some_same(a: &ParamSet, b: &ParamSet) -> bool {
    a.iter().any(|v| b.find(&v.id).is_some_and(|w| (v.v, &v.text, v.keys.as_ref().map(|k| k.len())) == (w.v, &w.text, w.keys.as_ref().map(|k| k.len()))))
}
/// Every node and effect of a project, and where it is: of timelines that are not read, those whose text has one of `ids` (what is looked for).
fn parts<'a>(p: &'a Project, ids: Vec<Id>, f: &mut dyn FnMut(At, &'a ByAi, Part<'a>)) {
    for s in p.sequences.having_ids(ids) {
        for t in s.tracks() {
            for c in &t.clips {
                let at = At::Clip(s.id, c.id);
                c.grade.iter().chain(&c.versions).flat_map(|g| &g.nodes).for_each(|n| f(at, &c.by_ai, Part::Node(n)));
                c.fx.iter().for_each(|e| f(at, &c.by_ai, Part::Fx(e, "effects")));
                c.afx.iter().for_each(|e| f(at, &c.by_ai, Part::Fx(e, "sound")))
            }
            t.fx.iter().for_each(|e| f(At::Track(s.id, t.id), &t.by_ai, Part::Fx(e, "effects")));
            t.afx.iter().for_each(|e| f(At::Track(s.id, t.id), &t.by_ai, Part::Fx(e, "sound")))
        }
        let at = At::Timeline(s.id);
        s.grade.iter().flat_map(|g| &g.nodes).for_each(|n| f(at, &s.by_ai, Part::Node(n)));
        s.fx.iter().for_each(|e| f(at, &s.by_ai, Part::Fx(e, "effects")));
        s.master_fx.iter().chain(s.buses.iter().flat_map(|b| &b.afx)).for_each(|e| f(at, &s.by_ai, Part::Fx(e, "sound")))
    }
    for g in &p.groups {
        g.graphs().flat_map(|x| &x.nodes).for_each(|n| f(At::Group(g.id), &g.by_ai, Part::Node(n)));
        g.fx.iter().for_each(|e| f(At::Group(g.id), &g.by_ai, Part::Fx(e, "effects")))
    }
    for m in p.media.values() {
        for (i, g) in m.grades.iter().enumerate() {
            g.nodes.iter().for_each(|n| f(At::Medium(m.id, i), &m.by_ai, Part::Node(n)))
        }
    }
    for s in &p.stills {
        s.grade.nodes.iter().for_each(|n| f(At::Still(s.id), &p.by_ai, Part::Node(n)))
    }
}
/// Who made the colour of a still.
pub fn of_still(p: &Project, still: Id) -> Vec<String> {
    makers(p, At::Still(still), &p.by_ai, "colour")
}
/// Who made a part of this kind of what is there.
fn makers(p: &Project, at: At, by: &ByAi, kind: &str) -> Vec<String> {
    let what = match at {
        At::Medium(m, i) => p.media.get(&m).and_then(|m| m.grades.get(i)).map_or(String::new(), |g| format!("{}{}", crate::by_ai::VERSION, g.name)),
        At::Still(s) => format!("{DEFAULT}{STILL}{s}"),
        _ => kind.to_string(),
    };
    by.iter().filter(|(_, w)| w.contains(&what)).map(|(who, _)| who.clone()).collect()
}
type Ids<V> = crate::ids::HashMap<Id, V>;
/// Notes who made what this step copied, on what it was copied to. Whether it noted anything.
pub(crate) fn note(base: &Project, p: &mut Project, done: &dyn Fn(&Clip, &Clip) -> Vec<&'static str>) -> bool {
    let (said, onto) = (PARTS.take(), ONTO.take());
    let mut new: Vec<(At, String, String)> = vec![];
    if !said.is_empty() {
        // (every node and effect of the project is asked whether it is one of these: a table of ids)
        let back: Ids<Id> = said.iter().map(|(a, b)| (*b, *a)).collect();
        // (a copy of a copy that was made on the way)
        let first = |id: Id| (0..16).try_fold(id, |x, _| back.get(&x).filter(|y| **y != x).copied().ok_or(x)).unwrap_or_else(|x| x);
        let from: Ids<Id> = back.iter().map(|(to, f)| (*to, if to == f { *f } else { first(*to) })).collect();
        let wanted: crate::ids::HashSet<Id> = from.values().copied().collect();
        let mut known: Ids<Vec<(At, Vec<String>, Part)>> = Ids::default();
        parts(base, wanted.iter().copied().collect(), &mut |at, by, x| {
            if wanted.contains(&x.id()) {
                known.entry(x.id()).or_default().push((at, makers(base, at, by, x.kind()), x))
            }
        });
        if known.values().flatten().any(|k| !k.1.is_empty()) {
            parts(p, from.keys().copied().collect(), &mut |at, _, x| {
                let Some(k) = from.get(&x.id()).and_then(|f| known.get(f)) else { return };
                // (of a still and of the clip that it was grabbed from, the one that it is)
                let exact = k.iter().any(|s| s.2.same(&x));
                for (_, who, _) in k.iter().filter(|s| s.0 != at && if exact { s.2.same(&x) } else { s.2.like(&x) }) {
                    let what = match at {
                        At::Medium(m, i) => base_name(p, m, i),
                        _ => x.kind().to_string(),
                    };
                    new.extend(who.iter().map(|w| (at, w.clone(), what.clone())))
                }
            })
        }
    }
    for (by, to) in onto {
        let Some((s, c)) = p.sequences.having_id(to).find_map(|s| s.clip(to).map(|c| (s.id, c))) else { continue };
        let did = base.sequences.get(&s).and_then(|s| s.clip(to)).map_or(TAKEN.to_vec(), |a| done(a, c));
        for (who, what) in &by {
            new.extend(what.iter().filter(|w| TAKEN.contains(&w.as_str()) && did.contains(&w.as_str())).map(|w| (At::Clip(s, to), who.clone(), w.clone())))
        }
    }
    // a still that is grabbed keeps who made the colour of its clip
    for s in p.stills.iter().filter(|s| !base.stills.iter().any(|x| x.id == s.id)) {
        if let Some(c) = base.sequences.having_id(s.source_clip).find_map(|q| q.clip(s.source_clip)) {
            new.extend(c.by_ai.iter().filter(|x| x.1.contains("colour")).map(|x| (At::Still(s.id), x.0.clone(), format!("{DEFAULT}{STILL}{}", s.id))))
        }
    }
    put(new, p)
}
fn base_name(p: &Project, m: Id, i: usize) -> String {
    p.media.get(&m).and_then(|m| m.grades.get(i)).map_or(String::new(), |g| format!("{}{}", crate::by_ai::VERSION, g.name))
}
fn put(new: Vec<(At, String, String)>, p: &mut Project) -> bool {
    let mut any = false;
    for (at, who, what) in new {
        let has = |by: &ByAi| by.get(&who).is_some_and(|w| w.contains(&what));
        let add = |by: &mut BTreeMap<String, std::collections::BTreeSet<String>>| _ = by.entry(who.clone()).or_default().insert(what.clone());
        any |= match at {
            At::Clip(s, c) => !p.seq(s).and_then(|s| s.clip(c)).is_none_or(|c| has(&c.by_ai)) && p.clip_mut(s, c).map(|c| add(&mut c.by_ai)).is_ok(),
            At::Track(s, t) => !p.seq(s).and_then(|s| s.track(t)).is_none_or(|t| has(&t.by_ai)) && p.track_mut(s, t).map(|t| add(&mut t.by_ai)).is_ok(),
            At::Timeline(s) => !p.seq(s).is_none_or(|s| has(&s.by_ai)) && p.seq_mut(s).map(|s| add(&mut s.by_ai)).is_ok(),
            At::Medium(m, _) => !p.media.get(&m).is_none_or(|m| has(&m.by_ai)) && p.media_mut(m).map(|m| add(&mut m.by_ai)).is_ok(),
            At::Group(g) => p.groups.iter_mut().find(|x| x.id == g && !has(&x.by_ai)).map(|g| add(&mut g.by_ai)).is_some(),
            At::Still(_) => !has(&p.by_ai) && {
                add(&mut p.by_ai);
                true
            },
        }
    }
    any
}
