//! Opening and closing time (G-97). A ripple moves what begins at or after the edit point. On a track that is not the edit's own
//! nothing is ever cut or shortened: an item that spans the edit point, or begins inside the time that is closed, stays; what lies
//! behind it moves by the full amount, or the whole track stays and is named. Linked items of a moved clip move with it.
use super::transaction::{Ed, Tr};
use crate::model::*;
use pn_base::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Tracks that follow a ripple besides the edit's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RippleTracks {
    /// Those with sync lock.
    #[default]
    Locked,
    All,
    /// These; none = only the edit's own tracks.
    Only(Vec<Id>),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RippleOptions {
    pub tracks: RippleTracks,
}
/// `clips` clips moved by `by` (the last one's amount when they differ).
#[derive(Clone, Debug, PartialEq)]
pub struct RippleMoved {
    pub track: Id,
    pub by: Time,
    pub clips: usize,
}
/// What ripples did to the tracks, the edit's own among them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RippleReport {
    pub moved: Vec<RippleMoved>,
    /// Tracks that should have followed and did not (no room, or locked), and those on which a linked item was left behind.
    pub stayed: Vec<Id>,
}
impl RippleReport {
    pub(crate) fn stay(&mut self, track: Id) {
        if !self.stayed.contains(&track) {
            self.stayed.push(track);
        }
    }
    fn add(&mut self, m: RippleMoved) {
        match self.moved.iter_mut().find(|x| x.track == m.track) {
            Some(x) => (x.by, x.clips) = (x.by + m.by, x.clips.max(m.clips)),
            None => self.moved.push(m),
        }
    }
    fn merge(&mut self, o: RippleReport) {
        o.moved.into_iter().for_each(|m| self.add(m));
        o.stayed.into_iter().for_each(|t| self.stay(t));
    }
}
thread_local! { static SCOPE: RefCell<Option<(RippleOptions, RippleReport)>> = const { RefCell::new(None) }; }
/// Runs edits with these options and reports what their ripples did. Edits outside of it ripple the tracks with sync lock.
pub fn rippling<R>(o: RippleOptions, f: impl FnOnce() -> Result<R>) -> Result<(R, RippleReport)> {
    struct Restore(Option<(RippleOptions, RippleReport)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCOPE.with(|s| *s.borrow_mut() = self.0.take());
        }
    }
    let _outer = Restore(SCOPE.with(|s| s.borrow_mut().replace((o, RippleReport::default()))));
    let r = f()?;
    let mut said = SCOPE.with(|s| s.borrow_mut().take()).map(|s| s.1).unwrap_or_default();
    // there and back again
    said.moved.retain(|m| m.by.0 != 0);
    Ok((r, said))
}
thread_local! { static UNLINKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// Runs edits that take no word about links of their own (place, paste) with links followed, or ignored (GT-5, GT-6).
pub fn following_links<R>(on: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            UNLINKED.with(|x| x.set(self.0))
        }
    }
    let _outer = Restore(UNLINKED.with(|x| x.replace(!on)));
    f()
}
pub(crate) fn links_in_scope() -> bool {
    !UNLINKED.with(|x| x.get())
}
pub(crate) fn tracks_in_scope() -> RippleTracks {
    SCOPE.with(|s| s.borrow().as_ref().map(|s| s.0.tracks.clone()).unwrap_or_default())
}
pub(crate) fn report(r: RippleReport) {
    SCOPE.with(|s| {
        if let Some(s) = &mut *s.borrow_mut() {
            s.1.merge(r);
        }
    })
}

/// What begins at or after `at` moves by `d`; the edit's own tracks have points of their own.
pub(crate) struct Step {
    pub at: Time,
    pub d: Time,
    pub own: Vec<(Tr, Time)>,
}
/// How far what begins at a time moves on one track: points in order with the sum up to each.
pub(crate) struct Table(Vec<(Time, Time)>);
impl Table {
    fn new(steps: &[Step], tr: Option<Tr>, only_own: bool) -> Table {
        let point = |s: &Step| s.own.iter().find(|o| Some(o.0) == tr).map(|o| o.1).or((!only_own).then_some(s.at));
        let mut t: Vec<(Time, Time)> = steps.iter().filter_map(|s| Some((point(s)?, s.d))).collect();
        t.sort_by_key(|x| x.0);
        let mut sum = Time::ZERO;
        t.iter_mut().for_each(|x| {
            sum += x.1;
            x.1 = sum;
        });
        Table(t)
    }
    fn at(&self, t: Time) -> Time {
        self.0[..self.0.partition_point(|x| x.0 <= t)].last().map_or(Time::ZERO, |x| x.1)
    }
    /// What begins at `t` moves this far by several ripples, one after the other.
    pub(crate) fn along(tables: &[Table], t: Time) -> Time {
        tables.iter().fold(Time::ZERO, |sum, x| sum + x.at(t + sum))
    }
}
fn began(stood: &HashMap<Id, Time>, c: &Clip) -> Time {
    stood.get(&c.id).copied().unwrap_or(c.start)
}
/// Clips of one track by index and how far they move.
pub(super) type Moves = Vec<(usize, Time)>;
/// How far a clip of a track would move if its track followed.
type By<'a> = &'a dyn Fn(Tr, &Clip) -> Time;

impl Ed<'_> {
    pub(crate) fn follows(&self, tr: Tr) -> bool {
        let t = self.t(tr);
        match &self.ripple {
            RippleTracks::Locked => t.sync_lock,
            RippleTracks::All => true,
            RippleTracks::Only(ids) => ids.contains(&t.id),
        }
    }
    /// Whether clips of the track stay apart when these move; `order`: and in their order, so that nothing jumps over what stays.
    pub(super) fn apart(&self, tr: Tr, moves: &Moves, order: bool) -> bool {
        let mut by = vec![Time::ZERO; self.t(tr).clips.len()];
        moves.iter().for_each(|(i, d)| by[*i] = *d);
        let mut at: Vec<(Time, Time)> = self.t(tr).clips.iter().zip(by).map(|(c, d)| (c.start + d, c.end() + d)).collect();
        if !order {
            at.sort()
        }
        at.first().is_none_or(|x| x.0.0 >= 0) && at.windows(2).all(|w| w[0].1 <= w[1].0)
    }
    /// Linked items that do not move with their partners by themselves: those that span an edit point, those that begin inside the time that
    /// is closed and those on tracks that do not follow. Returns them with the amount of their partners, and the tracks of those that cannot
    /// come along because a partner stays.
    fn pulled(&self, own: &[Tr], points: &[Time], by: By) -> (HashMap<Id, Time>, Vec<Tr>) {
        let open: Vec<Tr> = self.open_tracks();
        let mut points = points.to_vec();
        points.sort();
        let spans = |c: &Clip| points.get(points.partition_point(|p| *p <= c.start)).is_some_and(|p| *p < c.end());
        let (mut links, mut amounts): (HashSet<Id>, HashMap<Id, Time>) = Default::default();
        for tr in &open {
            let follows = own.contains(tr) || self.follows(*tr);
            for c in self.t(*tr).clips.iter().filter(|c| c.link != 0) {
                let d = by(*tr, c);
                // also who goes by another amount than a partner (an own track closes its own gap, another one what is closed at all)
                if spans(c) || !follows && d.0 != 0 || *amounts.entry(c.link).or_insert(d) != d {
                    links.insert(c.link);
                }
            }
        }
        let mut groups: HashMap<Id, Vec<(Tr, &ClipRef)>> = HashMap::new();
        if !links.is_empty() {
            for tr in &open {
                let clips = self.t(*tr).clips.iter().filter(|c| links.contains(&c.link));
                clips.for_each(|c| groups.entry(c.link).or_default().push((*tr, c)));
            }
        }
        let (mut out, mut left) = (HashMap::new(), vec![]);
        let was = self.p.seq(self.s.id);
        // an edited clip was in sync with what lay over it before the edit
        let reach = |tr: Tr, c: &Clip| {
            let old = was.filter(|_| own.contains(&tr)).and_then(|s| s.clip(c.id));
            (old.map_or(c.start, |o| o.start.min(c.start)), old.map_or(c.end(), |o| o.end().max(c.end())))
        };
        for group in groups.into_values() {
            let mut group: Vec<(Time, Time, Tr, &ClipRef)> = group
                .into_iter()
                .map(|(tr, c)| {
                    let (a, b) = reach(tr, c);
                    (a, b, tr, c)
                })
                .collect();
            group.sort_by_key(|x| x.0);
            // parts that lie over each other in time are in sync with each other
            let (mut k, mut end) = (0, Time::ZERO);
            for n in 0..=group.len() {
                if n < group.len() && (n == k || group[n].0 < end) {
                    end = if n == k { group[n].1 } else { end.max(group[n].1) };
                    continue;
                }
                let part: Vec<(Tr, &ClipRef)> = group[k..n].iter().map(|x| (x.2, x.3)).collect();
                let goes = |tr: Tr, c: &Clip| by(tr, c).0 != 0 && (own.contains(&tr) || self.follows(tr));
                // of those that begin last: one that moves
                if let Some((tr, last)) = part.iter().max_by_key(|x| (x.1.start, goes(x.0, x.1))) {
                    let d = by(*tr, last);
                    // held where it is by (b): it spans an edit point or begins inside the time that is closed
                    let held = |tr: Tr, c: &Clip| !own.contains(&tr) && (spans(c) || by(tr, c).0 == 0);
                    // a part that ends before the last one begins to move stays where it is, and so does what is in sync with it
                    let whole = part.iter().all(|(tr, c)| by(*tr, c) == d || held(*tr, c) && c.end() > last.start);
                    let moves = part.iter().any(|(tr, c)| (own.contains(tr) || self.follows(*tr)) && by(*tr, c) == d);
                    for (tr, c) in &part {
                        let apart = |(u, x): &(Tr, &ClipRef)| {
                            by(*u, x) != by(*tr, c) && x.start < c.end() && c.start < x.end() && (goes(*u, x) || goes(*tr, c))
                        };
                        if moves && !own.contains(tr) && (whole || d.0 != 0 && by(*tr, c) == d) {
                            out.insert(c.id, d);
                        } else if (spans(c) || held(*tr, c)) && part.iter().any(apart) {
                            left.push(*tr);
                        }
                    }
                }
                if n < group.len() {
                    (k, end) = (n, group[n].1);
                }
            }
        }
        (out, left)
    }
    /// What moves on the tracks that are not the edit's own; names those that cannot follow.
    /// `order`: clips keep their order (time opens and closes); a move by insert carries some past others.
    pub(crate) fn followers(&mut self, own: &[Tr], points: &[Time], by: By, order: bool) -> Vec<(Tr, Moves)> {
        // Tracks that would follow and cannot. Who is linked to a clip on one of them is not pulled by it (Q-046), which may leave another
        // track without room: looked at again until no further track stays.
        let mut stays: Vec<Tr> = vec![];
        loop {
            let at = |tr: Tr, c: &Clip| if stays.contains(&tr) { Time::ZERO } else { by(tr, c) };
            let (pulled, left) = if self.links { self.pulled(own, points, &at) } else { Default::default() };
            let (mut out, mut named, mut more) = (vec![], left, vec![]);
            for tr in self.all().into_iter().filter(|tr| !own.contains(tr)) {
                let follows = self.follows(tr);
                let clips = self.t(tr).clips.iter().enumerate();
                let alone = |c: &Clip| if follows { at(tr, c) } else { Time::ZERO };
                let moves = |f: &dyn Fn(&Clip) -> Time| -> Moves { clips.clone().map(|(i, c)| (i, f(c))).filter(|m| m.1.0 != 0).collect() };
                if stays.contains(&tr) {
                    // it stays as a whole, also what a partner would pull
                    named.push(tr);
                    continue;
                }
                let all = moves(&|c| pulled.get(&c.id).copied().unwrap_or_else(|| alone(c)));
                if all.is_empty() {
                    continue;
                }
                let without = moves(&alone);
                let chosen = if self.t(tr).locked {
                    None
                } else if self.apart(tr, &all, order) {
                    Some(all.clone())
                } else {
                    Some(without.clone()).filter(|m| !m.is_empty() && self.apart(tr, m, order))
                };
                if chosen.as_ref() != Some(&all) {
                    named.push(tr);
                }
                if chosen.is_none() && !without.is_empty() {
                    more.push(tr);
                }
                out.extend(chosen.map(|m| (tr, m)));
            }
            if more.is_empty() {
                for tr in named {
                    let id = self.t(tr).id;
                    self.report.stay(id);
                }
                return out;
            }
            stays.extend(more);
        }
    }
    /// How an edited track moves by these steps when it has the room for all of them (`own_moves`).
    pub(crate) fn own_table(&self, tr: Tr, steps: &[Step]) -> Table {
        Table::new(steps, Some(tr), !self.follows(tr))
    }
    /// What moves on one of the edited tracks: with everything that happens, else (named) only with its own part of it.
    fn own_moves(&mut self, tr: Tr, steps: &[Step]) -> Moves {
        let moves = |t: Table| -> Moves { self.t(tr).clips.iter().enumerate().map(|(i, c)| (i, t.at(began(&self.stood, c)))).filter(|m| m.1.0 != 0).collect() };
        let mine = moves(Table::new(steps, Some(tr), true));
        let all = if self.follows(tr) { moves(Table::new(steps, Some(tr), false)) } else { mine.clone() };
        if all == mine || self.apart(tr, &all, true) {
            return all;
        }
        let id = self.t(tr).id;
        self.report.stay(id);
        mine
    }
    pub(crate) fn shift_clips(&mut self, moves: Vec<(Tr, Moves)>) -> Result<()> {
        self.check_locked_partners(moves.iter().flat_map(|(tr, m)| m.iter().map(|m| (*tr, m.0))))?;
        for (tr, m) in moves {
            let Some(last) = m.last() else { continue };
            let moved = RippleMoved { track: self.t(tr).id, by: last.1, clips: m.len() };
            self.report.add(moved);
            let t = self.tm(tr);
            m.into_iter().for_each(|(i, d)| Arc::make_mut(&mut t.clips[i]).start += d);
            if !t.clips.is_sorted_by_key(|c| c.start) {
                t.clips.sort_by_key(|c| c.start);
            }
        }
        Ok(())
    }
    pub(crate) fn own_of(steps: &[Step]) -> Vec<Tr> {
        let mut own: Vec<Tr> = steps.iter().flat_map(|s| s.own.iter().map(|o| o.0)).collect();
        own.sort_by_key(|t| (t.0 as u8, t.1));
        own.dedup();
        own
    }
    /// Moves everything by the steps (times before the edit, in order).
    pub(crate) fn ripple(&mut self, steps: &[Step]) -> Result<()> {
        if let RippleTracks::Only(ids) = &self.ripple {
            ids.iter().try_for_each(|id| self.track(*id).map(drop))?;
        }
        let own = Self::own_of(steps);
        let points: Vec<Time> = steps.iter().map(|s| s.at).collect();
        let (others, mine) = (Table::new(steps, None, false), own.iter().map(|tr| Table::new(steps, Some(*tr), false)).collect::<Vec<_>>());
        let stood = self.stood.clone();
        let mut moves = self.followers(&own, &points, &|tr, c| own.iter().position(|o| *o == tr).map_or(&others, |i| &mine[i]).at(began(&stood, c)), true);
        moves.extend(own.into_iter().map(|tr| (tr, self.own_moves(tr, steps))).collect::<Vec<_>>());
        self.shift_clips(moves)
    }
    /// The same for some tracks alone.
    pub(crate) fn ripple_on(&mut self, tracks: &[Tr], steps: &[Step]) -> Result<()> {
        let moves = tracks.iter().map(|tr| (*tr, self.own_moves(*tr, steps))).collect();
        self.shift_clips(moves)
    }
    /// The own tracks of an insert at `t` (G-97 a, c): these, and where it falls into a clip those of its linked partners, which are cut there
    /// too. Where links are ignored they are not, and are named.
    pub(crate) fn insert_points(&mut self, tracks: &[Tr], t: Time) -> Vec<(Tr, Time)> {
        let mut own: Vec<(Tr, Time)> = vec![];
        for tr in tracks {
            if !own.contains(&(*tr, t)) {
                own.push((*tr, t))
            }
        }
        let spans = |e: &Self, tr: Tr| e.t(tr).at(t).filter(|(_, c)| c.start < t && c.link != 0).map(|(_, c)| c.link);
        let links: Vec<Id> = tracks.iter().filter_map(|tr| spans(self, *tr)).collect();
        for tr in self.all() {
            if tracks.contains(&tr) || !spans(self, tr).is_some_and(|l| links.contains(&l)) {
                continue;
            }
            if self.links {
                // (one on a locked track stops the edit)
                if !self.t(tr).locked {
                    own.push((tr, t))
                }
            } else {
                let id = self.t(tr).id;
                self.report.stay(id)
            }
        }
        own
    }
    /// Opens d > 0 at `at`; the edit's own tracks from their points in `own`, where a clip that spans one is divided. Markers too.
    pub fn open_time(&mut self, at: Time, d: Time, own: &[(Tr, Time)]) -> Result<()> {
        let d = self.whole(d);
        self.check_locked_partners(
            own.iter().filter_map(|(tr, t)| self.t(*tr).at(*t).filter(|(_, c)| c.start < *t).map(|(i, _)| (*tr, i))),
        )?;
        for (tr, t) in own {
            self.split_track(*tr, *t);
        }
        self.relink();
        self.ripple(&[Step { at, d, own: own.to_vec() }])?;
        self.map_markers(|t| if t >= at { t + d } else { t });
        Ok(())
    }
    /// Removes [a, b) from the edit's own tracks and closes it up; markers inside collect at a.
    pub fn close_time(&mut self, a: Time, b: Time, edited: &[Tr]) -> Result<()> {
        self.close_ranges(&[(a, b, edited.to_vec())])
    }
    /// The same for several disjoint, sorted ranges, each with its own tracks.
    pub fn close_ranges(&mut self, ranges: &[(Time, Time, Vec<Tr>)]) -> Result<()> {
        // what is cut counts like what moves (G-97 e); what is taken out as a whole leaves nothing behind that could be out of sync
        let cut: Vec<(Tr, usize)> = ranges
            .iter()
            .flat_map(|(a, b, own)| own.iter().map(move |tr| (*a, *b, *tr)))
            .flat_map(|(a, b, tr)| {
                let clips = self.t(tr).clips.iter().enumerate();
                let cut = move |c: &ClipRef| c.start < b && a < c.end() && (c.start < a || b < c.end());
                clips.filter(move |(_, c)| cut(c)).map(move |(i, _)| (tr, i)).collect::<Vec<_>>()
            })
            .collect();
        self.check_locked_partners(cut.into_iter())?;
        for (a, b, own) in ranges.iter().rev() {
            own.iter().for_each(|tr| self.carve(*tr, *a, *b));
        }
        self.relink();
        self.ripple(&self.closing(ranges))?;
        self.close_markers(&self.insides(ranges));
        Ok(())
    }
    pub(crate) fn close_markers(&mut self, ranges: &[(Time, Time, Vec<Tr>)]) {
        self.map_markers(|t| {
            let gone = ranges.iter().map(|(a, b, _)| if t >= *b { *b - *a } else { (t - *a).max(Time::ZERO) });
            t - gone.fold(Time::ZERO, |x, y| x + y)
        });
    }
    /// How much of d the edit's own tracks can all close in front of what follows their points.
    pub(crate) fn can_give(&self, own: &[(Tr, Time)], d: Time) -> Time {
        own.iter().fold(d, |d, (tr, at)| {
            let t = self.t(*tr);
            let i = t.clips.partition_point(|c| c.start < *at);
            let before = if i == 0 { Time::ZERO } else { t.clips[i - 1].end() };
            t.clips.get(i).map_or(d, |c| d.min(c.start - before))
        })
    }
    /// Closes [a, b), which the edit emptied on its own tracks; they move from points of their own.
    pub(crate) fn close_own(&mut self, a: Time, b: Time, own: &[(Tr, Time)]) -> Result<()> {
        let a = b + self.whole(a - b);
        if a == b {
            return Ok(());
        }
        self.ripple(&[Step { at: b, d: a - b, own: own.to_vec() }])?;
        self.map_markers(|t| if t >= b { t - (b - a) } else { t.min(a) });
        Ok(())
    }
    /// Time that can be closed after clips were taken out: per group of overlapping removals, where all its tracks are empty.
    pub fn closable(&self, mut gone: Vec<(Tr, Time, Time)>, also: &[Tr]) -> Vec<(Time, Time, Vec<Tr>)> {
        gone.sort_by_key(|g| g.1);
        let (mut out, mut k): (Vec<(Time, Time, Vec<Tr>)>, usize) = (vec![], 0);
        while k < gone.len() {
            let (a, mut b, mut tracks) = (gone[k].1, gone[k].2, also.to_vec());
            while k < gone.len() && (gone[k].1 < b || gone[k].1 == a) {
                b = b.max(gone[k].2);
                if !tracks.contains(&gone[k].0) {
                    tracks.push(gone[k].0);
                }
                k += 1;
            }
            for (x, y) in self.free_ranges(a, b, &tracks) {
                match out.last_mut() {
                    // sounds that meet between two frames leave one time
                    Some((_, end, of)) if *end == x && self.snap(x) != x && of.len() == tracks.len() && of.iter().all(|t| tracks.contains(t)) => {
                        *end = y
                    }
                    _ => out.push((x, y, tracks.clone())),
                }
            }
        }
        out
    }
    /// The whole frames of each range.
    pub(crate) fn insides(&self, ranges: &[(Time, Time, Vec<Tr>)]) -> Vec<(Time, Time, Vec<Tr>)> {
        ranges.iter().filter_map(|(a, b, own)| self.inside(*a, *b).map(|(a, b)| (a, b, own.clone()))).collect()
    }
    /// Closes the whole frames of each range. Ranges that touch are one closed time, whatever tracks they belong to: on tracks that are not
    /// the edit's own only what begins at or after its end moves.
    pub(crate) fn closing(&self, ranges: &[(Time, Time, Vec<Tr>)]) -> Vec<Step> {
        let mut end = Time::MAX;
        let mut next = Time::MAX;
        let mut steps: Vec<Step> = ranges
            .iter()
            .rev()
            .filter_map(|(a, b, own)| {
                if *b != next {
                    end = *b
                }
                next = *a;
                let (x, y) = self.inside(*a, *b)?;
                Some(Step { at: self.s.rate.snap_down(end), d: x - y, own: own.iter().map(|tr| (*tr, y)).collect() })
            })
            .collect();
        steps.reverse();
        steps
    }
}
