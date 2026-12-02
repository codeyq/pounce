//! Edges that are trimmed as one. Each edge moves once, and one amount holds for all: the most that the tightest of them can give.
use super::primitives::{trim_head, trim_tail};
use super::ripple::{Closed, Step};
use super::source::SLOP;
use super::transaction::{Ed, Tr, tx};
use super::trim::Edge;
use crate::model::*;
use pn_base::*;
use std::collections::BTreeMap;

/// How a set of edges is trimmed.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TrimBy {
    /// The cut at every edge, with both its sides.
    Roll,
    /// The edges alone, as far as there is room. A cut whose sides are both named rolls.
    Edge,
    /// The same, over what is beside them.
    Over,
    /// Time opens or closes at every edge, once where several lie at one time: heads go against tails, so that all of them open or all of them
    /// close. A cut whose sides are both named rolls.
    Ripple,
}
/// What keeps a set of edges from going further.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The media of the clip end (at its head: begin).
    Media(Id, bool),
    /// The clip is one frame long.
    Short(Id),
    /// The clip is beside the edge of the other.
    Beside(Id, Id),
    /// The timeline begins.
    Start(Id),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Trimmed {
    /// What the first of the named edges moved by.
    pub by: Time,
    /// Everything that was moved: clip, head, and whether it went against the first one.
    pub edges: Vec<(Id, bool, bool)>,
    /// Those of the named ones that nobody else of them took along, by their times: one for every cut.
    pub led: Vec<(Id, bool)>,
    /// What stopped it when that is less than was asked.
    pub stop: Option<Stop>,
}
/// Trims these edges (clip, head) and what is linked to them by one amount.
pub fn trim_set(p: &mut Project, seq: Id, list: &[(Id, bool)], by: TrimBy, delta: Time, linked: bool) -> Result<Trimmed> {
    tx(p, seq, |e| {
        e.links = linked;
        let set = e.set_of(list, by, linked)?;
        let ask = e.snap(delta);
        let (lo, hi) = e.set_reach(&set, by == TrimBy::Over);
        let d = ask.clamp(lo.0, hi.0);
        let stop = if d == ask { None } else if ask.0 > 0 { hi.1 } else { lo.1 };
        let edges = set.all().map(|(x, against)| (e.c(x.0, x.1).id, x.2, against)).collect();
        let led = set.led.iter().map(|x| (e.c(x.0, x.1).id, x.2)).collect();
        if d.0 != 0 {
            e.move_set(&set, by == TrimBy::Over, d)?;
        }
        Ok(Trimmed { by: d, edges, led, stop })
    })
}
#[derive(Default)]
struct Set {
    led: Vec<Edge>,
    /// What moves and nothing else does.
    moving: Vec<Edge>,
    /// What opens or closes time, by the times at which it does.
    steps: Vec<Vec<Edge>>,
    /// The tails of `steps` go against the amount, not the heads.
    flip: bool,
}
impl Set {
    fn against(&self, head: bool) -> bool {
        head != self.flip
    }
    /// Whether it is a caption that goes along with its clip: none of its track was named, and it is not captions alone that are trimmed.
    fn along(&self, tr: Tr) -> bool {
        tr.0 == TrackKind::Subtitle && !self.led.iter().any(|x| x.0 == tr) && self.all().any(|(x, _)| x.0.0 != TrackKind::Subtitle)
    }
    /// Every edge, and whether it goes against the amount.
    fn all(&self) -> impl Iterator<Item = (Edge, bool)> {
        self.moving.iter().map(|x| (*x, false)).chain(self.steps.iter().flatten().map(|x| (*x, self.against(x.2))))
    }
}
type Bound = (Time, Option<Stop>);

impl Ed<'_> {
    fn edge_at(&self, x: Edge) -> Time {
        let c = self.c(x.0, x.1);
        if x.2 { c.start } else { c.end() }
    }
    /// Where time opens or closes on the tracks that have no edge of their own in it: with what follows the first tail, behind the last head.
    fn step_at(&self, step: &[Edge]) -> Time {
        let of = |head: bool| step.iter().filter(move |x| x.2 == head).map(|x| self.edge_at(*x));
        of(false).min().or(of(true).max()).unwrap_or_default()
    }
    fn set_of(&self, list: &[(Id, bool)], by: TrimBy, linked: bool) -> Result<Set> {
        let mut named: Vec<Edge> = vec![];
        for (id, head) in list {
            let (tr, i) = self.target(*id)?;
            named.push((tr, i, *head));
        }
        let Some(first) = named.first().copied() else { return Ok(Set::default()) };
        // what was named in which order says nothing
        named.sort_by_key(|x| (self.edge_at(*x), x.0.0 as u8, x.0.1, x.1, x.2));
        named.dedup();
        // the clips of a cut
        let cut = |x: &Edge| {
            let (t, i) = (self.t(x.0), x.1);
            if x.2 { t.adjacent_prev(i).map(|l| (i - 1, i, l.id, self.c(x.0, i).id)) } else { t.adjacent_next(i).map(|r| (i, i + 1, self.c(x.0, i).id, r.id)) }
        };
        let both = |x: &Edge| cut(x).filter(|(l, r, ..)| named.contains(&(x.0, *l, false)) && named.contains(&(x.0, *r, true)));
        let (mut moving, mut led): (Vec<Edge>, Vec<Edge>) = Default::default();
        for x in &named {
            let id = self.c(x.0, x.1).id;
            let with = match (by, if by == TrimBy::Roll { cut(x) } else { both(x) }) {
                (_, Some((.., l, r))) => self.roll_edges(l, r, linked)?,
                (TrimBy::Roll, None) if x.2 => self.roll_edges(0, id, linked)?,
                (TrimBy::Roll, None) => self.roll_edges(id, 0, linked)?,
                (TrimBy::Ripple, None) => continue,
                _ => self.edges(x.0, x.1, x.2, linked),
            };
            if !moving.contains(x) {
                led.push(*x);
            }
            with.into_iter().for_each(|w| if !moving.contains(&w) { moving.push(w) });
        }
        let mut steps: Vec<Vec<Edge>> = vec![];
        let alone = named.iter().filter(|x| by == TrimBy::Ripple && both(x).is_none() && !moving.contains(x));
        let sets: Vec<(Edge, Vec<Edge>)> = alone.map(|x| (*x, self.edges(x.0, x.1, x.2, linked))).collect();
        for (n, (x, with)) in sets.iter().enumerate() {
            // what another of them takes along with all of its own
            let within = |o: &[Edge]| with.iter().all(|w| o.contains(w));
            if sets.iter().enumerate().any(|(m, (_, o))| m != n && within(o) && (o.len() > with.len() || m < n)) {
                continue;
            }
            led.push(*x);
            if let Some(w) = with.iter().find(|w| moving.contains(w) || steps.iter().flatten().any(|y| y == *w)) {
                bail!("clip:{} would move twice: two of the edits take it along; trim them one after the other, or with linked=false", self.c(w.0, w.1).id);
            }
            // one time opens once; a track has one edge in it
            let at = self.step_at(with);
            match steps.iter_mut().find(|s| self.step_at(s) == at && with.iter().all(|w| s.iter().all(|y| y.0 != w.0))) {
                Some(s) => s.extend(with),
                None => steps.push(with.clone()),
            }
        }
        led.sort_by_key(|x| self.edge_at(*x));
        // one that rolls goes the way it is asked to, as a tail that ripples does
        let flip = first.2 && steps.iter().flatten().any(|x| *x == first);
        Ok(Set { led, moving, steps, flip })
    }
    /// How far the first edge may move back and on, and what stops it there.
    fn set_reach(&self, set: &Set, over: bool) -> (Bound, Bound) {
        let down = |x: Time| self.s.rate.snap_down(x.max(Time::ZERO));
        let (mut lo, mut hi): (Bound, Bound) = ((-Time::MAX, None), (Time::MAX, None));
        // going one way (1 on, -1 back) takes `k` times as much of `room`
        let mut within = |way: i64, k: i64, room: Time, stop: Stop| {
            let most = if k > 1 { down(Time(room.0 / k)) } else { down(room) };
            if k > 0 && way > 0 && most < hi.0 {
                hi = (most, Some(stop))
            }
            if k > 0 && way < 0 && -most > lo.0 {
                lo = (-most, Some(stop))
            }
        };
        // of each clip: what its head and its tail do, and whether they ripple
        let mut clips: BTreeMap<(u8, usize, usize), (Tr, [i64; 2], [bool; 2])> = BTreeMap::new();
        for (n, (x, against)) in set.all().enumerate() {
            let c = clips.entry((x.0.0 as u8, x.0.1, x.1)).or_insert((x.0, [0; 2], [false; 2]));
            c.1[!x.2 as usize] = if against { -1 } else { 1 };
            c.2[!x.2 as usize] = n >= set.moving.len();
        }
        // (a caption that goes along with its clip limits nothing: G-97 h)
        for ((.., i), (tr, [a, b], rippled)) in clips.iter().filter(|x| !set.along(x.1.0)) {
            let c = self.c(*tr, *i);
            let (h, t) = self.src(*tr, c).room(c, SLOP);
            for way in [1, -1] {
                within(way, -a * way, h, Stop::Media(c.id, true));
                within(way, b * way, t, Stop::Media(c.id, false));
                within(way, (a - b) * way, c.dur - self.fd(), Stop::Short(c.id));
            }
            // what is beside it and does not go along; what opens between them is not counted on
            let alone = |i: usize, side: usize| clips.get(&(tr.0 as u8, tr.1, i)).map_or(0, |x| if x.2[side] { 0 } else { x.1[side] });
            let track = self.t(*tr);
            let gap = |l: usize| track.clips[l + 1].start - track.clips[l].end();
            for way in [1, -1] {
                if !rippled[0] && *a != 0 {
                    // (in front of the first clip there is the beginning, and nothing covers that)
                    match i.checked_sub(1) {
                        Some(l) if !over => within(way, (alone(l, 1) - a) * way, gap(l), Stop::Beside(track.clips[l].id, c.id)),
                        Some(l) if alone(l, 1) == *a && gap(l).0 == 0 => {}
                        _ => within(way, -a * way, c.start, Stop::Start(c.id)),
                    }
                }
                if !rippled[1] && *b != 0 && !over && i + 1 < track.clips.len() {
                    within(way, (b - alone(i + 1, 0)) * way, gap(*i), Stop::Beside(track.clips[i + 1].id, c.id));
                }
            }
        }
        (lo, hi)
    }
    fn move_edge(&mut self, id: Id, head: bool, d: Time) -> Result<()> {
        let (tr, i) = self.find(id)?;
        let src = self.src(tr, self.c(tr, i));
        let c = self.cm(tr, i);
        if head { trim_head(c, d, &src) } else { trim_tail(c, d, &src) }
        Ok(())
    }
    fn move_set(&mut self, set: &Set, over: bool, d: Time) -> Result<()> {
        // from here on by their ids: what is cut off and what ripples changes the places
        let moving: Vec<(Id, bool, Time)> = set.moving.iter().map(|x| (self.c(x.0, x.1).id, x.2, self.edge_at(*x))).collect();
        let along: Vec<Id> = set.moving.iter().filter(|x| set.along(x.0)).map(|x| self.c(x.0, x.1).id).collect();
        let g = if set.flip { -d } else { d };
        // what rolls makes room before time closes, and takes of it after it has opened
        if g.0 < 0 {
            self.move_edges_of(moving, over, d, &along)?;
            self.ripple_set(set, g)
        } else {
            self.ripple_set(set, g)?;
            self.move_edges_of(moving, over, d, &along)
        }
    }
    /// Opens (or closes, g < 0) the steps of the set.
    fn ripple_set(&mut self, set: &Set, g: Time) -> Result<()> {
        if set.steps.is_empty() {
            return Ok(());
        }
        // a ripple needs the unlocked tracks of everyone who is linked to what moves
        self.check_locked_partners(set.steps.iter().flatten().map(|x| (x.0, x.1)))?;
        let (mut steps, mut edges) = (vec![], vec![]);
        let mut closed: Vec<Closed> = vec![];
        for s in &set.steps {
            // captions lose what is closed, also those that begin or end with their clip
            let s: Vec<Edge> = s.iter().filter(|x| g.0 > 0 || !set.along(x.0)).copied().collect();
            for head in [true, false].into_iter().filter(|_| g.0 < 0) {
                let of: Vec<Edge> = s.iter().filter(|x| x.2 == head).copied().collect();
                closed.extend(self.closed_at(&of, -g));
            }
            let heads = s.iter().all(|x| x.2);
            // what closes behind a head lies behind where it is then
            let behind = |head: bool| if head && g.0 < 0 { -g } else { Time::ZERO };
            let own = s.iter().map(|x| (x.0, self.edge_at(*x))).collect();
            steps.push(Step { at: self.step_at(&s) + behind(heads), d: self.whole(g), own });
            edges.extend(s.iter().map(|x| (self.c(x.0, x.1).id, x.2)));
        }
        steps.sort_by_key(|s| s.at);
        let shape = |e: &mut Ed| edges.iter().try_for_each(|(id, head)| e.move_edge(*id, *head, if *head { -g } else { g }));
        if g.0 < 0 {
            self.stood = set.steps.iter().flatten().filter(|x| x.2).map(|x| (self.c(x.0, x.1).id, self.edge_at(*x))).collect();
            shape(self)?;
            let ranges: Vec<(Time, Time)> = steps.iter().filter(|s| s.own.iter().any(|o| o.0.0 != TrackKind::Subtitle)).map(|s| (s.at + s.d, s.at)).collect();
            self.close_captions(&closed, &ranges, &steps, &[], 0)?;
        }
        self.ripple(&steps)?;
        self.stood.clear();
        for s in steps.iter().rev() {
            self.map_markers(|t| if t >= s.at { t + s.d } else if s.d.0 < 0 { t.min(s.at + s.d) } else { t });
        }
        if g.0 > 0 {
            shape(self)?;
        }
        Ok(())
    }
    fn move_edges_of(&mut self, mut moving: Vec<(Id, bool, Time)>, over: bool, d: Time, along: &[Id]) -> Result<()> {
        // in front first, and of a cut the side that makes room: what covers finds what went along already out of its way
        moving.sort_by_key(|(_, head, at)| (*at, *head));
        if d.0 > 0 {
            moving.reverse();
        }
        for (id, head, _) in moving {
            let (tr, i) = self.find(id)?;
            let at = self.edge_at((tr, i, head));
            // a caption that has no room stays
            let (lo, hi) = self.reach((tr, i, head), over);
            if along.contains(&id) && (d < lo || d > hi) {
                continue;
            }
            if over && head == (d.0 < 0) {
                let (a, b) = if head { ((at + d).max(Time::ZERO), at) } else { (at, at + d) };
                self.carve(tr, a, b);
            }
            self.move_edge(id, head, d)?;
        }
        if over {
            self.relink();
        }
        Ok(())
    }
}
