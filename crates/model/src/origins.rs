//! Which numbers mean the same thing. A number (`Id`) is unique in a project, but given by every copy that goes its own way, and it was given again after an undo. So
//! it is noted who gave it: an opening of a project gives its numbers under a name of its own (an origin, a random one). After an undo it goes on behind all that it
//! has given; where an edit brings numbers that were given already (a draft that was made elsewhere), it takes another name. A number by its origin is one thing in
//! every state that has it, whatever became of it since; one of two origins is two things.
use crate::model::Project;
use pn_base::Id;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::sync::Arc;

/// More are not kept: of the oldest ones nobody knows any more then.
const MOST: usize = 4096;
/// So many numbers follow each other in a place of one's own.
pub(crate) const BLOCK: Id = 1 << 16;
/// Who gave a number, and which one it was there: the same wherever it went.
pub type Origin = (u64, Id);
/// Numbers from `first` on are those of `of` from `from` on; `of` 0: nobody knows whose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    first: Id,
    of: u64,
    from: Id,
}
/// Which numbers were given by whom: below the first run nobody knows (a project of a version before).
#[derive(Clone, Debug, Default)]
pub struct Origins {
    runs: Arc<Vec<Run>>,
    /// The runs speak of the numbers below this one.
    known: Id,
}
/// It says who gave which number, not what a project is.
impl PartialEq for Origins {
    fn eq(&self, _: &Origins) -> bool {
        true
    }
}
/// Where an edit takes its numbers from, when they do not follow the last one of the state (`end` is 0 when they do).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lane {
    pub(crate) first: Id,
    pub(crate) next: Id,
    pub(crate) end: Id,
    /// What stands in the state that is edited is below.
    pub(crate) below: Id,
}
/// What a number of another state is here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Here {
    /// The same thing, under this number.
    Is(Id),
    /// It was made there, and is nothing here.
    Other,
    /// Nobody noted it.
    Unknown,
}
impl Origins {
    /// Nothing is noted, and nothing is written.
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }
    /// What is known ends at `next`: numbers below that nobody noted are of nobody.
    fn upto(&mut self, next: Id) {
        if self.known < next && !self.runs.is_empty() {
            self.note(self.known, next, 0, self.known)
        }
        if self.known > next && self.runs.last().is_some_and(|r| r.first >= next) {
            Arc::make_mut(&mut self.runs).retain(|r| r.first < next)
        }
        self.known = next;
    }
    /// Behind the last number of which something is noted.
    pub(crate) fn end(&self) -> Id {
        self.known
    }
    /// The last one that gave numbers.
    pub(crate) fn last(&self) -> Option<u64> {
        self.runs.last().map(|r| r.of)
    }
    /// An edit has given the numbers from `first` up to `end`: those of them that nothing is noted of (what came from elsewhere is) are of `giver`.
    pub(crate) fn settle(&mut self, first: Id, end: Id, giver: u64) {
        let was = self.clone();
        self.upto(first);
        for (at, next, o) in was.parts(first, end) {
            let (of, from) = o.unwrap_or((giver, at));
            self.note(at, next, of, from)
        }
    }
    /// The numbers from `first` up to `end`, as far as each part of them is of one.
    fn parts(&self, first: Id, end: Id) -> Vec<(Id, Id, Option<Origin>)> {
        let (mut at, mut out) = (first, vec![]);
        while at < end {
            let k = self.runs.partition_point(|r| r.first <= at);
            let next = self.runs.get(k).map_or(if at < self.known { self.known } else { end }, |r| r.first).clamp(at + 1, end);
            out.push((at, next, self.of(at)));
            at = next
        }
        out
    }
    /// The numbers from `first` up to `end` are those of `of` from `from` on.
    fn note(&mut self, first: Id, end: Id, of: u64, from: Id) {
        // (the usual one: the next number of the same)
        if first == self.known && self.runs.last().is_some_and(|r| r.of == of && r.from + (first - r.first) == from) {
            self.known = end;
            return;
        }
        let runs = Arc::make_mut(&mut self.runs);
        // what was given for nothing is given again
        while runs.last().is_some_and(|r| r.first >= first) {
            runs.pop();
        }
        if first > self.known && runs.last().is_some_and(|r| r.of != 0) {
            runs.push(Run { first: self.known, of: 0, from: self.known })
        }
        let goes_on = runs.last().is_some_and(|r| r.of == of && (of == 0 || r.from + (first - r.first) == from));
        if !goes_on && !(of == 0 && runs.is_empty()) {
            runs.push(Run { first, of, from })
        }
        self.known = end;
        if runs.len() > MOST {
            shorten(runs)
        }
    }
    /// Who gave a number.
    pub fn of(&self, n: Id) -> Option<Origin> {
        if n >= self.known {
            return None;
        }
        let i = self.runs.partition_point(|r| r.first <= n);
        let r = self.runs.get(i.checked_sub(1)?).filter(|r| r.of != 0)?;
        Some((r.of, n - r.first + r.from))
    }
    /// The number that something has here.
    pub fn number(&self, (of, i): Origin) -> Option<Id> {
        let end = |k: usize| self.runs.get(k + 1).map_or(self.known, |r| r.first);
        self.runs.iter().enumerate().find(|(k, r)| r.of == of && i >= r.from && i - r.from < end(*k).saturating_sub(r.first)).map(|(_, r)| i - r.from + r.first)
    }
    /// All numbers that it has, or had, here.
    pub(crate) fn numbers(&self, (of, i): Origin) -> Vec<Id> {
        let end = |k: usize| self.runs.get(k + 1).map_or(self.known, |r| r.first);
        self.runs.iter().enumerate().filter(|(k, r)| r.of == of && i >= r.from && i - r.from < end(*k).saturating_sub(r.first)).map(|(_, r)| i - r.from + r.first).collect()
    }
    /// Who has given some of them.
    pub fn givers(&self) -> impl Iterator<Item = u64> + '_ {
        self.runs.iter().map(|r| r.of).filter(|o| *o != 0)
    }
    /// The numbers from `first` up to `end` are of `of`, those of which nothing is noted.
    pub(crate) fn lay_rest(&mut self, first: Id, end: Id, of: u64) {
        for (at, next, o) in self.clone().parts(first, end) {
            if o.is_none() {
                self.lay(at, next, of, at)
            }
        }
    }
    /// Everything that was given here is known there: that one was made from this one, as far as numbers tell it.
    pub fn within(&self, there: &Origins) -> bool {
        let end = |k: usize| self.runs.get(k + 1).map_or(self.known, |r| r.first);
        self.runs.iter().enumerate().filter(|(k, r)| r.of != 0 && end(*k) > r.first).all(|(k, r)| there.number((r.of, r.from + (end(k) - r.first - 1))).is_some())
    }
    /// Below this number both say the same of every number.
    fn fork(&self, other: &Origins) -> Id {
        let n = self.runs.iter().zip(other.runs.iter()).take_while(|(a, b)| a == b).count();
        let end = |o: &Origins| o.runs.get(n).map_or(o.known, |r| r.first);
        end(self).min(end(other))
    }
    /// Numbers of another state, as they are in this one.
    pub fn reads<'a>(&'a self, there: &'a Origins) -> Reads<'a> {
        Reads { here: self, there, below: self.fork(there), known: self.runs.first().map_or(Id::MAX, |r| r.first) }
    }
    /// Every number is `by` higher.
    pub(crate) fn shift(&mut self, by: Id) {
        for r in Arc::make_mut(&mut self.runs) {
            r.first += by
        }
        self.known += by;
    }
    /// Numbers of another state come: its `first` up to `end`, every one `by` higher than there.
    pub(crate) fn adopt(&mut self, there: &Origins, first: Id, end: Id, by: Id) {
        for (at, next, o) in there.parts(first, end) {
            let (of, from) = o.unwrap_or((0, at + by));
            self.note(at + by, next + by, of, from)
        }
    }
    /// What is noted there of these numbers (every one `by` higher than there) and not here: those of another state that came. `own`: numbers of things that are here, of which what is
    /// noted stays (a number that nothing has there, of a save, says nothing of them).
    pub(crate) fn learn(&mut self, there: &Origins, first: Id, end: Id, by: Id, own: &std::collections::BTreeSet<Id>) {
        for (at, next, o) in there.parts(first, end) {
            let Some((of, from)) = o else { continue };
            for (x, y) in self.unknown(of, from, from + (next - at)) {
                let (mut a, b) = (at + by + (x - from), at + by + (y - from));
                for n in own.range(a..b).copied().chain([b]).collect::<Vec<_>>() {
                    if a < n {
                        self.lay(a, n, of, a - by - at + from)
                    }
                    a = n + 1
                }
            }
        }
    }
    /// Of the numbers that `of` gave from `a` up to `b`, those of which nothing is noted here.
    fn unknown(&self, of: u64, a: Id, b: Id) -> Vec<(Id, Id)> {
        // (some of them may be known, and others not)
        let mut new = vec![(a, b)];
        for (k, r) in self.runs.iter().enumerate().filter(|x| x.1.of == of) {
            let end = self.runs.get(k + 1).map_or(self.known, |r| r.first);
            let (a, b) = (r.from, r.from + end.saturating_sub(r.first));
            new = new.into_iter().flat_map(|(x, y)| [(x, y.min(a)), (x.max(b), y)]).filter(|(x, y)| x < y).collect()
        }
        new
    }
    /// Whatever is noted there and not here is noted behind all that is, under numbers that nothing has (`next` is the first): what was given is known, and nothing that is here is called
    /// otherwise by it. The first number that is free then.
    fn hear(&mut self, there: &Origins, next: Id) -> Id {
        let mut next = next.max(self.known);
        for (at, end, o) in there.parts(1, there.known) {
            let Some((of, from)) = o else { continue };
            for (x, y) in self.unknown(of, from, from + (end - at)) {
                self.lay(next, next + (y - x), of, x);
                next += y - x
            }
        }
        next
    }
    /// The highest number that `of` has given, as far as is noted.
    fn highest(&self, of: u64) -> Option<Id> {
        let end = |k: usize| self.runs.get(k + 1).map_or(self.known, |r| r.first);
        self.runs.iter().enumerate().filter(|(k, r)| r.of == of && end(*k) > r.first).map(|(k, r)| r.from + (end(k) - r.first) - 1).max()
    }
    /// The numbers from `first` up to `end` are of `of`, whatever was noted of them.
    pub(crate) fn lay(&mut self, first: Id, end: Id, of: u64, from: Id) {
        let was = self.clone();
        self.upto(first);
        self.note(first, end, of, from);
        for (at, next, o) in was.parts(end, was.known) {
            let (of, from) = o.unwrap_or((0, at));
            self.note(at, next, of, from)
        }
    }
    /// What an older state says, in whose place things of that state are now; the numbers behind it stay those that were given here.
    pub fn behind(&self, old: &Origins, next: Id) -> Origins {
        let mut out = old.clone();
        out.upto(next);
        if self.known > next {
            out.adopt(self, next, self.known, 0)
        }
        out
    }
}
/// Of the oldest ones but the first nobody knows any more.
fn shorten(runs: &mut Vec<Run>) {
    let first = runs[1].first;
    runs.splice(1..MOST / 4, [Run { first, of: 0, from: first }]);
}
/// How numbers of one state read in another one.
#[derive(Clone, Copy)]
pub struct Reads<'a> {
    here: &'a Origins,
    there: &'a Origins,
    below: Id,
    known: Id,
}
impl Reads<'_> {
    pub fn number(&self, n: Id) -> Here {
        if n < self.below {
            return if n >= self.known && self.here.of(n).is_some() { Here::Is(n) } else { Here::Unknown };
        }
        match self.there.of(n) {
            Some(o) => match self.here.number(o) {
                Some(m) => Here::Is(m),
                // (nobody noted here what this number is: it may be that one)
                None if n < self.here.known && self.here.of(n).is_none() => Here::Unknown,
                None => Here::Other,
            },
            None => Here::Unknown,
        }
    }
    /// They are states of one line, or copies of one: something was noted in both by the same.
    pub fn related(&self) -> bool {
        self.here.runs.iter().any(|r| r.of != 0 && self.there.runs.iter().any(|x| x.of == r.of))
    }
}
impl Project {
    /// What the numbers of another state are here.
    pub fn reads<'a>(&'a self, there: &'a Project) -> Reads<'a> {
        self.origins.reads(&there.origins)
    }
    /// The state that is edited has numbers below this one: one that is not was not given yet, or was undone.
    pub fn given(&self) -> Id {
        if self.lane.end == 0 { self.next_id } else { self.lane.below }
    }
    /// With what an earlier state of the same opening noted of its numbers, also of things that were undone since: whoever still has one of those has that thing, and no other.
    pub(crate) fn knows(&mut self, there: &Project) {
        self.knows_of(&there.origins);
        self.next_id = self.next_id.max(there.next_id)
    }
    /// The numbers from `first` on that things have, and of which nothing is noted, are of `giver`: those and no others (where several share a film, others give numbers there too).
    pub(crate) fn gave(&mut self, first: Id, giver: u64) {
        for n in crate::ways::numbers_of(self).range(first..).copied().collect::<Vec<_>>() {
            if self.origins.of(n).is_none() {
                self.origins.lay(n, n + 1, giver, n)
            }
        }
    }
    /// With what was noted of numbers elsewhere in this opening.
    fn knows_of(&mut self, there: &Origins) {
        self.origins.learn(there, 1, there.end(), 0, &Default::default())
    }
    /// With the numbers of saves of this opening (`synced`), which no state of its history has: things that were made or brought in since may have the same numbers as they.
    pub(crate) fn hears_of(&mut self, there: &Origins) {
        self.next_id = self.origins.hear(there, self.next_id)
    }
    /// A number is given for a save (`synced`): this save is told from every other one.
    pub(crate) fn saved_by(&mut self, giver: u64) -> Origin {
        let at = self.next_id.max(self.origins.end());
        let n = self.origins.highest(giver).map_or(at, |h| at.max(h + 1));
        self.origins.lay(at, at + 1, giver, n);
        self.next_id = at + 1;
        (giver, n)
    }
    /// Things of an older state come back, whose numbers are below `next`.
    pub fn come_back(&mut self, next: Id) {
        if self.lane.end != 0 {
            self.lane.below = self.lane.below.max(next);
            self.lane.next = self.lane.next.max(next).min(self.lane.end)
        }
        self.next_id = self.next_id.max(next)
    }
    /// It is that state, wherever the next numbers come from.
    pub fn is_as(&self, o: &Project) -> bool {
        *self == *o || Project { lane: o.lane, next_id: o.next_id, ..self.clone() } == *o
    }
    /// A project that was made and is opened for the first time: its numbers have an origin as well.
    pub fn begun(mut self) -> Project {
        let next = self.next_id;
        self.origins = Origins::default();
        self.origins.settle(0, next, new_origin());
        self
    }
}
/// Numbers that are free, far from those that others may give at the same time.
pub(crate) fn apart(next: Id) -> std::ops::Range<Id> {
    let at = (next / BLOCK + 2 + new_origin() % (1 << 14)) * BLOCK;
    at..at + BLOCK
}
/// A name that nothing else has.
pub(crate) fn new_origin() -> u64 {
    u64::from_str_radix(&crate::doc::new_uuid()[..16], 16).unwrap_or(1).max(1)
}
// Written as texts, one for each run: "first origin", "first origin number-there", "first" (nobody knows); the last one is where they end.
impl Serialize for Origins {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let run = |r: &Run| match r.of {
            0 => format!("{}", r.first),
            o if r.from == r.first => format!("{} {o:016x}", r.first),
            o => format!("{} {o:016x} {}", r.first, r.from),
        };
        s.collect_seq(self.runs.iter().map(run).chain([self.known.to_string()]))
    }
}
impl<'de> Deserialize<'de> for Origins {
    /// What cannot be read is as if nothing had been noted.
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Origins, D::Error> {
        let v = serde_json::Value::deserialize(d)?;
        Ok(v.as_array().and_then(|l| read(l)).unwrap_or_default())
    }
}
fn read(l: &[serde_json::Value]) -> Option<Origins> {
    let (last, l) = l.split_last()?;
    let known: Id = last.as_str()?.parse().ok()?;
    let mut runs: Vec<Run> = vec![];
    for x in l {
        let mut w = x.as_str()?.split(' ');
        let first: Id = w.next()?.parse().ok()?;
        let of = w.next().map_or(Some(0), |o| u64::from_str_radix(o, 16).ok())?;
        let from = w.next().map_or(Some(first), |n| n.parse().ok())?;
        if runs.last().is_some_and(|r| r.first >= first) || first >= known || from.checked_add(known).is_none() {
            return None;
        }
        runs.push(Run { first, of, from })
    }
    Some(Origins { runs: Arc::new(runs), known })
}
