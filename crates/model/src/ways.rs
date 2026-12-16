//! Two states that went their own ways from a common one become one project again: object by object, field by field. What only one of them changed is taken from it;
//! what both changed is a conflict, which somebody decides. Numbers that mean the same thing are known by who gave them (`origins`).
use crate::merge::{map_clip, map_comp, map_ids};
use crate::merge3::{self, Conflict, Ctx, Side};
use crate::model::*;
use crate::origins::Here;
use pn_base::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Joined {
    /// With the numbers of `ours`.
    pub p: Project,
    /// Both sides changed it and nobody has decided: as it is in `ours`.
    pub open: Vec<Conflict>,
    /// What was decided.
    pub settled: Vec<(Conflict, Side)>,
    /// Numbers of `theirs` that are others in `p`.
    pub numbers: BTreeMap<Id, Id>,
    /// What did not fit together any more and was mended.
    pub mended: Vec<String>,
}
/// Whether a state may have become the other one: no number that it had means something else there.
pub fn comes_from(base: &Project, p: &Project) -> bool {
    let r = p.reads(base);
    numbers_of(base).into_iter().all(|n| r.number(n) != Here::Other)
}
pub(crate) fn numbers_of(p: &Project) -> BTreeSet<Id> {
    let all = std::cell::RefCell::new(BTreeSet::new());
    map_ids(&mut p.clone(), &|id| drop(all.borrow_mut().insert(*id)));
    let mut all = all.into_inner();
    all.remove(&0);
    all
}
/// A state with the numbers that its things have in another one.
pub fn in_numbers_of(here: &Project, there: &Project) -> Project {
    let (mut p, reads) = (there.clone(), here.reads(there));
    map_ids(&mut p, &|id| {
        if *id != 0 && let Here::Is(n) = reads.number(*id) {
            *id = n
        }
    });
    p
}
struct Renumbered {
    /// Those that are others now.
    numbers: BTreeMap<Id, Id>,
    /// What was made there.
    come: BTreeSet<Id>,
    /// How much higher that is.
    by: Id,
    /// The next one that is free.
    next: Id,
}
/// A state in the numbers of another one: what both have by theirs, what was made there by numbers that are free, in their order. `had`: what nobody noted is the
/// same thing where it is one of these (None: always).
fn renumber(here: &Project, t: &mut Project, had: Option<&BTreeSet<Id>>, least: Id) -> Renumbered {
    let there = t.clone();
    let reads = here.reads(&there);
    let free = here.next_id.max(least);
    let new = |n: Id| match reads.number(n) {
        Here::Is(_) => false,
        Here::Other => true,
        Here::Unknown => had.is_some_and(|h| !h.contains(&n)),
    };
    let come: BTreeSet<Id> = numbers_of(&there).into_iter().filter(|n| new(*n)).collect();
    let first = come.first().copied().unwrap_or(there.next_id);
    // (as they are, where nothing has them here)
    let used = numbers_of(here);
    let by = if come.iter().any(|n| used.contains(n) || had.is_some_and(|h| h.contains(n))) { free.saturating_sub(first) } else { 0 };
    let numbers = std::cell::RefCell::new(BTreeMap::new());
    map_ids(t, &|id| {
        if *id == 0 {
            return;
        }
        let n = match reads.number(*id) {
            Here::Is(n) => n,
            _ if new(*id) => *id + by,
            _ => *id,
        };
        if n != *id {
            numbers.borrow_mut().insert(*id, n);
            *id = n
        }
    });
    Renumbered { numbers: numbers.into_inner(), come, by, next: free.max(there.next_id + by) }
}
/// Another state of this project, or a part of one, in the numbers of this one, and the next number that is free then: nothing in it has the number of something else
/// that is here.
pub fn as_here(here: &Project, there: &Project) -> (Project, Id) {
    let mut t = there.clone();
    let r = renumber(here, &mut t, None, 0);
    (t, r.next)
}
/// `ours` with what became of `base` in `theirs`.
pub fn join(base: &Project, ours: &Project, theirs: &Project, decide: &dyn Fn(&Conflict) -> Option<Side>) -> Result<Joined> {
    join_as(base, ours, theirs, decide, false)
}
/// `strange`: `theirs` was written by something that does not share the film (an older copy put back, a version before, another program): what it made comes in,
/// and whatever it changed or took away of `base` is a conflict, also where `ours` left it as it was.
pub fn join_as(base: &Project, ours: &Project, theirs: &Project, decide: &dyn Fn(&Conflict) -> Option<Side>, strange: bool) -> Result<Joined> {
    ensure!(comes_from(base, ours), "the first one does not come from that common state: numbers that it has mean other things there");
    ensure!(comes_from(base, theirs), "the second one does not come from that common state: numbers that it has mean other things there");
    join_known(base, ours, theirs, decide, strange)
}
/// The same where it is known that both come from `base`, whatever they say of its numbers: a state of before something was made says nothing of it, and neither does a film that
/// was saved after it was undone.
pub(crate) fn join_known(base: &Project, ours: &Project, theirs: &Project, decide: &dyn Fn(&Conflict) -> Option<Side>, strange: bool) -> Result<Joined> {
    // (where both made a compound of a gapless storyline shorter, as it ends with what it shows when its inside is shorter, the join settles its length again:
    // when either answer comes to the same, nobody is asked)
    let moot = std::cell::RefCell::new(vec![]);
    let first = join_once(base, ours, theirs, &|c| if extent_of_compound(ours, c) { moot.borrow_mut().push(c.clone()); Some(Side::Ours) } else { decide(c) }, strange)?;
    let moot = moot.into_inner();
    if moot.is_empty() {
        return Ok(first);
    }
    let other = join_once(base, ours, theirs, &|c| if extent_of_compound(ours, c) { Some(Side::Theirs) } else { decide(c) }, strange)?;
    if other.p == first.p && other.open == first.open {
        let mut j = first;
        j.settled.retain(|(c, _)| !moot.contains(c));
        return Ok(j);
    }
    join_once(base, ours, theirs, decide, strange)
}
/// A conflict about where a compound of a gapless timeline begins or ends.
fn extent_of_compound(ours: &Project, c: &Conflict) -> bool {
    let Some(id) = c.object.strip_prefix("clip:").and_then(|x| x.parse::<Id>().ok()) else { return false };
    ["dur", "start", "key_origin", "src_in"].contains(&c.field.as_str()) && ours.sequences.having(&["\"gapless\": true"]).any(|s| s.gapless && s.clip(id).is_some_and(|x| x.is_nested()))
}
fn join_once(base: &Project, ours: &Project, theirs: &Project, decide: &dyn Fn(&Conflict) -> Option<Side>, strange: bool) -> Result<Joined> {
    ensure!(!theirs.foreign.carries() || *theirs.foreign == *ours.foreign, "the second one holds what a newer version of Pounce wrote, which this one does not know: it would be lost. Merge with that version");
    // everything in the numbers of `ours`
    let (b, mut t) = (in_numbers_of(ours, base), theirs.clone());
    let from_base = theirs.reads(base);
    let had: BTreeSet<Id> = numbers_of(base).into_iter().map(|n| if let Here::Is(m) = from_base.number(n) { m } else { n }).collect();
    let Renumbered { numbers, come, by, next } = renumber(ours, &mut t, Some(&had), base.next_id);
    let first = come.first().copied().unwrap_or(theirs.next_id);
    let came: BTreeMap<Id, Id> = come.iter().map(|n| (n + by, *n)).collect();
    let whose = |n: Id| match came.get(&n) {
        Some(m) => theirs.origins.of(*m),
        None => ours.origins.of(n),
    };
    let mut c = Ctx { decide: Some(decide), next, whose: Some(&whose), strange, ..Default::default() };
    let mut p = merge3::all(&b, ours, &t, &mut c).map_err(|e| anyhow!("{}", e.into_iter().map(|c| c.text).collect::<Vec<_>>().join("; ")))?;
    missing(&mut p, ours, &t, &mut c);
    if !come.is_empty() {
        p.origins.learn(&theirs.origins, first, theirs.next_id, by, &numbers_of(ours));
    }
    p.next_id = c.next;
    let Ctx { out: open, settled, told, .. } = c;
    let mut mended = told;
    // (a photo that one of them put into another album while the other one developed it has one edit there too)
    if open.is_empty() {
        crate::edit::spread_photos(ours, &mut p);
        // (a compound of a storyline whose inside has less to show now, of one of them or of both together, ends with what it shows, as by one hand)
        mended.extend(crate::edit::gapless::joined(&mut p, &b))
    }
    if open.is_empty() && !crate::validate::validate(&p).is_empty() {
        mended.extend(crate::load::settle(&mut p, true)?);
        let bad = crate::validate::validate(&p);
        ensure!(bad.is_empty(), "what comes out is no project: {}", bad.into_iter().take(4).collect::<Vec<_>>().join("; "));
    }
    // (records of consent in the order in which they were written down, whichever side wrote them)
    crate::decisions::in_order(&mut p);
    Ok(Joined { p, open, settled, numbers, mended })
}
/// Sound that was recorded with a medium, and its mattes.
fn with_it(m: &MediaItem) -> impl Iterator<Item = Id> + '_ {
    m.synced.iter().map(|s| s.media).chain(m.mattes.iter().map(|a| a.media))
}
/// What one side deleted and the other one uses: it comes back, or what uses it goes.
fn missing(p: &mut Project, ours: &Project, theirs: &Project, c: &mut Ctx) {
    // (what comes back may use more)
    for _ in 0..64 {
        let mut gone: BTreeMap<Id, (&'static str, String)> = BTreeMap::new();
        {
            let kind = |id: Id| -> Option<&'static str> {
                let (o, t) = (ours, theirs);
                if o.media.contains_key(&id) || t.media.contains_key(&id) {
                    return (!p.media.contains_key(&id)).then_some("media");
                }
                if o.sequences.contains_key(&id) || t.sequences.contains_key(&id) {
                    return (!p.sequences.contains_key(&id)).then_some("timeline");
                }
                if o.comps.contains_key(&id) || t.comps.contains_key(&id) {
                    return (!p.comps.contains_key(&id)).then_some("comp");
                }
                let group = |p: &Project| p.groups.iter().any(|g| g.id == id);
                if group(o) || group(t) {
                    return (!group(p)).then_some("group");
                }
                let bin = |p: &Project| p.bins.iter().any(|b| b.id == id);
                ((bin(o) || bin(t)) && !bin(p)).then_some("bin")
            };
            let found = std::cell::RefCell::new(&mut gone);
            for k in p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips) {
                map_clip(&mut k.clone(), &|id| {
                    if let Some(what) = kind(*id) {
                        found.borrow_mut().entry(*id).or_insert((what, format!("clip:{}", k.id)));
                    }
                })
            }
            for k in p.comps.values() {
                map_comp(&mut k.clone(), &|id| {
                    if let Some(what) = kind(*id) {
                        found.borrow_mut().entry(*id).or_insert((what, format!("comp:{}", k.id)));
                    }
                })
            }
            for m in p.media.values() {
                for id in with_it(m) {
                    if let Some(what) = kind(id) {
                        found.borrow_mut().entry(id).or_insert((what, format!("media:{}", m.id)));
                    }
                }
            }
            let homes = p.media.values().map(|m| (m.bin, format!("media:{}", m.id))).chain(p.sequences.values().map(|s| (s.bin, format!("timeline:{}", s.id)))).chain(p.comps.values().map(|k| (k.bin, format!("comp:{}", k.id)))).chain(p.bins.iter().map(|b| (b.parent, format!("bin:{}", b.id))));
            for (id, user) in homes.filter(|h| h.0 != 0) {
                if kind(id) == Some("bin") {
                    found.borrow_mut().entry(id).or_insert(("bin", user));
                }
            }
            for q in &p.queue {
                if kind(q.sequence) == Some("timeline") {
                    found.borrow_mut().entry(q.sequence).or_insert(("timeline", format!("job:{}", q.id)));
                }
            }
        }
        if gone.is_empty() {
            break;
        }
        for (id, (what, user)) in gone {
            let here = match what {
                "media" => ours.media.contains_key(&id),
                "timeline" => ours.sequences.contains_key(&id),
                "comp" => ours.comps.contains_key(&id),
                "bin" => ours.bins.iter().any(|b| b.id == id),
                _ => ours.groups.iter().any(|g| g.id == id),
            };
            // (the side that deleted it, and the one that uses it)
            let keeps = if here { Side::Ours } else { Side::Theirs };
            let of = if here { ours } else { theirs };
            let uses = if what == "bin" { "lies in it" } else { "uses it" };
            match c.add(&format!("{what}:{id}"), "", format!("was deleted by one, and {user} of the other {uses}")) == keeps {
                true => match what {
                    "media" => drop(of.media.get(&id).map(|m| p.media.insert(id, m.clone()))),
                    "timeline" => drop(of.sequences.get(&id).map(|s| p.sequences.insert(id, s.clone()))),
                    "comp" => drop(of.comps.get(&id).map(|k| p.comps.insert(id, k.clone()))),
                    "bin" => p.bins.extend(of.bins.iter().find(|b| b.id == id).cloned()),
                    _ => p.groups.extend(of.groups.iter().find(|g| g.id == id).cloned()),
                },
                false => without(p, id, what, if here { theirs } else { ours }, c),
            }
        }
    }
    // (a bin that nobody has)
    let bins: BTreeSet<Id> = p.bins.iter().map(|b| b.id).collect();
    let nowhere = |b: Id| b != 0 && !bins.contains(&b);
    p.media.values_mut().filter(|m| nowhere(m.bin)).for_each(|m| Arc::make_mut(m).bin = 0);
    p.sequences.values_mut().filter(|s| nowhere(s.bin)).for_each(|s| Arc::make_mut(s).bin = 0);
    p.comps.values_mut().filter(|k| nowhere(k.bin)).for_each(|k| Arc::make_mut(k).bin = 0);
    p.bins.iter_mut().filter(|b| nowhere(b.parent)).for_each(|b| b.parent = 0);
    // what a workflow knows of timelines that are gone
    if p.story.variants.keys().any(|k| !p.sequences.contains_key(k)) {
        let there: BTreeSet<Id> = p.sequences.keys().copied().collect();
        Arc::make_mut(&mut p.story).variants.retain(|k, _| there.contains(k))
    }
}
/// What uses a thing that stays deleted goes as well; a clip of a gapless timeline is what it is for `other`, who has deleted that, where they have it.
fn without(p: &mut Project, id: Id, what: &str, other: &Project, c: &mut Ctx) {
    if what == "bin" {
        // (what lies in it is in no bin)
        p.media.values_mut().filter(|m| m.bin == id).for_each(|m| Arc::make_mut(m).bin = 0);
        p.sequences.values_mut().filter(|s| s.bin == id).for_each(|s| Arc::make_mut(s).bin = 0);
        p.comps.values_mut().filter(|k| k.bin == id).for_each(|k| Arc::make_mut(k).bin = 0);
        p.bins.iter_mut().filter(|b| b.parent == id).for_each(|b| b.parent = 0);
        return;
    }
    let uses = |k: &ClipRef| {
        let hit = std::cell::Cell::new(false);
        map_clip(&mut k.clone(), &|x| {
            if *x == id {
                hit.set(true)
            }
        });
        hit.get()
    };
    for s in p.sequences.values_mut() {
        if !s.tracks().any(|t| t.clips.iter().any(uses)) {
            continue;
        }
        let (gapless, theirs) = (s.gapless, other.seq(s.id).filter(|_| what != "group"));
        for t in Arc::make_mut(s).tracks_mut().filter(|t| t.clips.iter().any(uses)) {
            let t = Arc::make_mut(t);
            if what == "group" {
                t.clips.iter_mut().filter(|k| k.group == id).for_each(|k| Arc::make_mut(k).group = 0);
            }
            for k in t.clips.iter_mut().filter(|k| gapless && uses(k)) {
                if let Some(x) = theirs.and_then(|q| q.clip(k.id)).filter(|x| !uses(x)) {
                    *k = Arc::new(Clip { start: k.start, ..(**x).clone() })
                }
            }
            t.clips.retain(|k| !uses(k))
        }
        let mut end = Time::ZERO;
        let apart = s.video.first().is_some_and(|t| !t.locked && t.clips.iter().any(|k| std::mem::replace(&mut end, k.end()) != k.start));
        if gapless && apart {
            *s = Arc::new(merge3::gapless::moved_up(s, c))
        }
    }
    for k in p.comps.values_mut() {
        map_comp(k, &|x| {
            if *x == id {
                *x = 0
            }
        })
    }
    for m in p.media.values_mut().filter(|m| with_it(m).any(|x| x == id)) {
        let m = Arc::make_mut(m);
        m.synced.retain(|s| s.media != id);
        m.mattes.retain(|a| a.media != id)
    }
    p.queue.retain(|q| q.sequence != id)
}
