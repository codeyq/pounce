//! Trimming. A delta > 0 moves an edge to the right. Limits: media handles, one frame minimum and (without ripple) neighbours.
use super::primitives::{trim_head, trim_tail, unscale};
use super::source::SLOP;
use super::transaction::{Ed, Sel, Tr, tx};
use crate::model::*;
use pn_base::*;

/// One moving edge: track, clip index, head?
pub(super) type Edge = (Tr, usize, bool);

impl Ed<'_> {
    /// The edge and the same edge of its linked partners. A pair may be cut at different times (split edit); where a link holds
    /// several clips of one track only edges cut at the same time belong together.
    pub(crate) fn edges(&self, tr: Tr, i: usize, head: bool, linked: bool) -> Vec<Edge> {
        let at = |tr: Tr, i: usize| if head { self.c(tr, i).start } else { self.c(tr, i).end() };
        let mut out = vec![(tr, i, head)];
        if linked {
            let ps = self.companions(tr, i);
            let pair = |x: Tr| ps.iter().filter(|p| p.tr == x).count() == 1 && ps.iter().all(|p| p.tr != tr);
            out.extend(ps.iter().filter(|p| p.tr != tr && (pair(p.tr) || at(p.tr, p.i) == at(tr, i))).map(|p| (p.tr, p.i, head)));
        }
        out
    }
    /// How far one edge may move: (furthest left, furthest right). `free` edges ignore their neighbour.
    fn reach(&self, (tr, i, head): Edge, free: bool) -> (Time, Time) {
        let (c, t) = (self.c(tr, i), self.t(tr));
        let down = |x: Time| self.s.rate.snap_down(x);
        let (h, tail) = self.src(tr, c).room(c, SLOP);
        let shrink = down(c.dur - self.fd()).max(Time::ZERO);
        if head {
            let gap = if i == 0 { c.start } else { c.start - t.clips[i - 1].end() };
            (-if free { down(h) } else { down(h.min(gap)) }, shrink)
        } else {
            let gap = t.clips.get(i + 1).map_or(Time::MAX, |n| n.start - c.end());
            (-shrink, if free { down(tail) } else { down(tail.min(gap)) })
        }
    }
    /// Range all edges can move together; an edge touching another moving edge is not limited by it.
    fn reach_all(&self, edges: &[Edge], ripple: bool) -> (Time, Time) {
        let has = |e: Edge| edges.contains(&e);
        edges.iter().fold((-Time::MAX, Time::MAX), |(lo, hi), e| {
            let t = self.t(e.0);
            let touching = if e.2 {
                e.1 > 0 && t.adjacent_prev(e.1).is_some() && has((e.0, e.1 - 1, false))
            } else {
                t.adjacent_next(e.1).is_some() && has((e.0, e.1 + 1, true))
            };
            let (a, b) = self.reach(*e, ripple || touching);
            (lo.max(a), hi.min(b))
        })
    }
    fn move_edges(&mut self, edges: &[Edge], d: Time) {
        for (tr, i, head) in edges {
            let src = self.src(*tr, self.c(*tr, *i));
            let c = self.cm(*tr, *i);
            if *head { trim_head(c, d, &src) } else { trim_tail(c, d, &src) }
        }
    }
    fn ripple_edges(&mut self, edges: &[Edge], d: Time) -> Result<()> {
        let head = edges[0].2;
        let own: Vec<(Tr, Time)> =
            edges.iter().map(|x| (x.0, if head { self.c(x.0, x.1).start } else { self.c(x.0, x.1).end() })).collect();
        // split edits: the other tracks move with whatever follows the first cut, or precedes the last one
        let points = own.iter().map(|o| o.1);
        let at = if head { points.max() } else { points.min() }.unwrap_or_default();
        let grow = if head { -d } else { d };
        if grow.0 > 0 {
            self.open_time(at, grow, &own)?;
            self.move_edges(edges, d);
        } else {
            self.move_edges(edges, d);
            if head {
                let own: Vec<(Tr, Time)> = own.into_iter().map(|(tr, t)| (tr, t + d)).collect();
                self.close_own(at, at + d, &own)?;
            } else {
                self.close_own(at + d, at, &own)?;
            }
        }
        Ok(())
    }
    /// Error text for an edge that cannot get where it was asked to go.
    fn too_far(&self, (tr, i, head): Edge, (lo, hi): (Time, Time)) -> String {
        let c = self.c(tr, i);
        let at = if head { c.start } else { c.end() };
        format!(
            "the {} of '{}' on {} can only move between {} and {}",
            if head { "start" } else { "end" },
            c.name,
            self.label(tr),
            self.tc((at + lo).max(Time::ZERO)),
            if hi == Time::MAX || hi.0 > i64::MAX / 2 { "any later time".into() } else { self.tc(at + hi) }
        )
    }
    pub(super) fn roll_edges(&self, left: Id, right: Id, linked: bool) -> Result<Vec<Edge>> {
        ensure!(left != 0 || right != 0, "name the clip on at least one side of the edit");
        let mut out = vec![];
        if left != 0 {
            let (tr, i) = self.target(left)?;
            out.extend(self.edges(tr, i, false, linked));
        }
        if right != 0 {
            let (tr, i) = self.target(right)?;
            if left != 0 {
                let touching = i > 0 && self.t(tr).adjacent_prev(i).is_some_and(|l| l.id == left);
                ensure!(touching, "the two clips do not touch");
            }
            for e in self.edges(tr, i, true, linked) {
                if !out.contains(&e) {
                    out.push(e);
                }
            }
        }
        // a partner's edit at the same time rolls as a whole, also when the other side belongs to another link
        let at = |e: &Edge| if e.2 { self.c(e.0, e.1).start } else { self.c(e.0, e.1).end() };
        let (cut, named) = (at(&out[0]), [left, right]);
        for e in out.clone().into_iter().filter(|e| at(e) == cut && !named.contains(&self.c(e.0, e.1).id)) {
            let t = self.t(e.0);
            let other =
                if e.2 { t.adjacent_prev(e.1).map(|_| (e.0, e.1 - 1, false)) } else { t.adjacent_next(e.1).map(|_| (e.0, e.1 + 1, true)) };
            // unlinked on the other side: that side was freed, so the partner's edit stays where it is
            let side = named[!e.2 as usize];
            let free = side != 0 && self.find(side).is_ok_and(|(tr, i)| self.c(tr, i).link == 0);
            if free && other.is_some_and(|o| self.c(o.0, o.1).link == 0) {
                out.retain(|x| x != &e);
                continue;
            }
            out.extend(other.filter(|o| !out.contains(o)));
        }
        Ok(out)
    }
}

/// Clamped by media handles, one frame minimum and (non-ripple) neighbours. Returns the delta applied. A ripple trim keeps the
/// clip's head where it is and moves everything behind the edit.
pub fn trim(p: &mut Project, seq: Id, clip: Id, head: bool, delta: Time, ripple: bool, linked: bool) -> Result<Time> {
    tx(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        e.links = linked;
        let edges = e.edges(tr, i, head, linked);
        let (lo, hi) = e.reach_all(&edges, ripple);
        let d = e.snap(delta).clamp(lo, hi);
        if d.0 != 0 {
            if ripple {
                // what changes nothing needs nobody's unlocked track
                e.check_locked_partners(edges.iter().map(|x| (x.0, x.1)))?;
                e.ripple_edges(&edges, d)?
            } else {
                e.move_edges(&edges, d)
            }
        }
        Ok(d)
    })
}
/// Moves the edit between two touching clips. Either id may be 0 for an edit next to a gap. Returns the delta applied.
pub fn roll(p: &mut Project, seq: Id, left: Id, right: Id, delta: Time, linked: bool) -> Result<Time> {
    tx(p, seq, |e| {
        let edges = e.roll_edges(left, right, linked)?;
        let (lo, hi) = e.reach_all(&edges, false);
        let d = e.snap(delta).clamp(lo, hi);
        e.move_edges(&edges, d);
        Ok(d)
    })
}
/// Shows source that is later by delta (timeline time) without moving the clip; keyframes and markers stay on their content.
/// Returns the delta applied.
pub fn slip(p: &mut Project, seq: Id, clip: Id, delta: Time, linked: bool) -> Result<Time> {
    tx(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        let mut all = vec![(tr, i)];
        if linked {
            all.extend(e.companions(tr, i).iter().map(|s| (s.tr, s.i)));
        }
        let endless = |e: &Ed, (tr, i): (Tr, usize)| !e.c(tr, i).has_source() || e.src(tr, e.c(tr, i)).end.is_none();
        ensure!(!endless(e, all[0]), "'{}' has no source range to slip", e.c(tr, i).name);
        all.retain(|x| !endless(e, *x));
        let (mut lo, mut hi) = (-Time::MAX, Time::MAX);
        for (tr, i) in &all {
            let (c, src) = (e.c(*tr, *i), e.src(*tr, e.c(*tr, *i)));
            let (h, t) = if c.freeze {
                let last = src.end.unwrap_or_default() - src.rate.map_or(Time(1), |r| r.frame_dur());
                (unscale(c.src_in, c.speed), unscale((last - c.src_in).max(Time::ZERO), c.speed))
            } else {
                let (h, t) = src.room(c, SLOP);
                if c.reverse && c.remap.len() < 2 { (t, h) } else { (h, t) }
            };
            lo = lo.max(-e.s.rate.snap_down(h));
            hi = hi.min(e.s.rate.snap_down(t));
        }
        let d = e.snap(delta).clamp(lo, hi);
        for (tr, i) in all.into_iter().filter(|_| d.0 != 0) {
            let src = e.src(tr, e.c(tr, i));
            let c = e.cm(tr, i);
            if c.remap.len() > 1 && !c.freeze {
                // the ramp is part of the content: slide along it
                c.key_origin += d;
                super::primitives::refresh_src_in(c);
                continue;
            }
            let by = if c.reverse { -scale_up(-d, c.speed) } else { scale_up(d, c.speed) };
            c.src_in = src.settle(c.src_in + by, c).max(Time::ZERO);
            if !c.freeze {
                c.key_origin += if c.reverse { -d } else { d };
            }
        }
        Ok(d)
    })
}
/// Moves the clip between its neighbours, which give and take; next to a gap it moves into the gap. Each of the two cuts moves like in a roll:
/// the linked halves of the neighbours give and take too. Returns the delta applied.
pub fn slide(p: &mut Project, seq: Id, clip: Id, delta: Time, linked: bool) -> Result<Time> {
    tx(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        let mut all = vec![(tr, i)];
        if linked {
            all.extend(e.companions(tr, i).iter().map(|s| (s.tr, s.i)));
        }
        let slid = |x: &Edge| all.contains(&(x.0, x.1));
        let mut edges: Vec<Edge> = vec![];
        for (tr, i) in &all {
            let (c, t) = (e.c(*tr, *i), e.t(*tr));
            let (prev, next) = (t.adjacent_prev(*i).filter(|_| !all.contains(&(*tr, i - 1))), t.adjacent_next(*i).filter(|_| !all.contains(&(*tr, i + 1))));
            for (l, r) in [(prev.map(|p| p.id), Some(c.id)), (Some(c.id), next.map(|n| n.id))] {
                let (Some(l), Some(r)) = (l, r) else { continue };
                for x in e.roll_edges(l, r, linked)?.into_iter().filter(|x| !slid(x)) {
                    if !edges.contains(&x) {
                        edges.push(x)
                    }
                }
            }
        }
        // what lies on the other side of an edge moves with it
        let (mut lo, mut hi) = (-Time::MAX, Time::MAX);
        for x in &edges {
            let beside = if x.2 { x.1.checked_sub(1).map(|k| (x.0, k, false)) } else { Some((x.0, x.1 + 1, true)) };
            let (a, b) = e.reach(*x, beside.is_some_and(|o| edges.contains(&o) || slid(&o)));
            (lo, hi) = (lo.max(a), hi.min(b));
        }
        for (tr, i) in &all {
            let (c, t) = (e.c(*tr, *i), e.t(*tr));
            let free = |k: usize, head: bool| all.contains(&(*tr, k)) || edges.contains(&(*tr, k, head));
            if i.checked_sub(1).is_none_or(|k| !free(k, false)) {
                lo = lo.max(-e.s.rate.snap_down(c.start - if *i == 0 { Time::ZERO } else { t.clips[i - 1].end() }));
            }
            if let Some(n) = t.clips.get(i + 1).filter(|_| !free(i + 1, true)) {
                hi = hi.min(e.s.rate.snap_down(n.start - c.end()));
            }
        }
        let d = e.snap(delta).clamp(lo.min(Time::ZERO), hi.max(Time::ZERO));
        if d.0 != 0 {
            e.move_edges(&edges, d);
            all.into_iter().for_each(|(tr, i)| e.cm(tr, i).start += d);
        }
        Ok(d)
    })
}
/// Trims (or extends) the head/tail of every given clip to t; fails when one cannot get there. Ripple closes or opens the time.
pub fn trim_to(p: &mut Project, seq: Id, clips: &[Id], t: Time, head: bool, ripple: bool) -> Result<()> {
    edges_to(p, seq, clips, t, head, ripple, false, true)
}
/// `linked`: their partners go along, those that t lies inside of, and those that begin (end) with them.
pub fn trim_to_with(p: &mut Project, seq: Id, clips: &[Id], t: Time, head: bool, ripple: bool, linked: bool) -> Result<()> {
    edges_to(p, seq, clips, t, head, ripple, linked, linked)
}
#[allow(clippy::too_many_arguments)]
fn edges_to(p: &mut Project, seq: Id, clips: &[Id], t: Time, head: bool, ripple: bool, with: bool, links: bool) -> Result<()> {
    tx(p, seq, |e| {
        let t = e.snap(t);
        e.links = links;
        let mut sel = e.select(clips, false)?;
        if with {
            let edge = |e: &Ed, s: &Sel| if head { e.c(s.tr, s.i).start } else { e.c(s.tr, s.i).end() };
            for s in sel.clone() {
                for x in e.companions(s.tr, s.i) {
                    let c = e.c(x.tr, x.i);
                    let goes = c.start < t && t < c.end() || edge(e, &x) == edge(e, &s);
                    if goes && sel.iter().all(|y| y.id != x.id) {
                        sel.push(x)
                    }
                }
            }
            sel.sort_by_key(|s| (s.tr.0 as u8, s.tr.1, s.i));
        }
        let edges: Vec<Edge> = sel.iter().map(|s| (s.tr, s.i, head)).collect();
        if ripple {
            e.check_locked_partners(edges.iter().map(|x| (x.0, x.1)))?;
        }
        let at = |e: &Ed, x: &Edge| if head { e.c(x.0, x.1).start } else { e.c(x.0, x.1).end() };
        for x in &edges {
            let (d, reach) = (t - at(e, x), e.reach(*x, ripple));
            ensure!(d >= reach.0 && d <= reach.1, "cannot trim to {}: {}", e.tc(t), e.too_far(*x, reach));
        }
        let first = at(e, &edges[0]);
        let grows = |e: &Ed, x: &Edge| (t > at(e, x)) != head && t != at(e, x);
        if !ripple {
            for x in &edges {
                let d = t - at(e, x);
                e.move_edges(&[*x], d);
            }
        } else if edges.iter().any(|x| grows(e, x)) {
            ensure!(
                edges.iter().all(|x| at(e, x) == first),
                "clips that start or end at different times cannot be extended with ripple together: extend them one by one"
            );
            e.ripple_edges(&edges, t - first)?;
        } else {
            let gone = edges.iter().filter(|x| at(e, x) != t).map(|x| (x.0, t.min(at(e, x)), t.max(at(e, x)))).collect();
            for x in &edges {
                let d = t - at(e, x);
                e.move_edges(&[*x], d);
            }
            let ranges = e.closable(gone, &[]);
            e.close_ranges(&ranges)?;
        }
        Ok(())
    })
}
/// How edits get to a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtendBy {
    /// Against a neighbour that touches, else into the gap.
    Roll,
    /// What follows moves along.
    Ripple,
    /// That edge alone, up to its neighbour.
    Resize,
}
/// Moves the edit at the head (true) or tail of each clip, and at its linked partners', to t or as far towards it as the media and the neighbours let
/// it; one after the other, each from where the ones before left it. Returns for each what was asked and what it moved by.
pub fn extend_edits(p: &mut Project, seq: Id, list: &[(Id, bool)], t: Time, by: ExtendBy, linked: bool) -> Result<Vec<(Time, Time)>> {
    tx(p, seq, |e| {
        let t = e.snap(t);
        e.links = linked;
        if by == ExtendBy::Ripple {
            return e.extend_rippling(list, t, linked);
        }
        let mut out = vec![];
        for (clip, head) in list {
            let (tr, i) = e.target(*clip)?;
            let track = e.t(tr);
            let (l, r, at) = if *head {
                (track.adjacent_prev(i).map_or(0, |c| c.id), *clip, e.c(tr, i).start)
            } else {
                (*clip, track.adjacent_next(i).map_or(0, |c| c.id), e.c(tr, i).end())
            };
            let edges = if by == ExtendBy::Roll { e.roll_edges(l, r, linked)? } else { e.edges(tr, i, *head, linked) };
            let (lo, hi) = e.reach_all(&edges, false);
            // sound that ends between frames takes its picture along by whole ones
            let ask = if edges.iter().all(|x| x.0.0 == TrackKind::Audio) { t - at } else { e.snap(t - at) };
            let d = ask.clamp(lo, hi);
            e.move_edges(&edges, d);
            out.push((ask, d));
        }
        Ok(out)
    })
}
impl Ed<'_> {
    /// The edits that lie at one time move as one: time opens and closes there once, however many tracks have an edit there.
    fn extend_rippling(&mut self, list: &[(Id, bool)], t: Time, linked: bool) -> Result<Vec<(Time, Time)>> {
        let mut edges: Vec<Edge> = vec![];
        let mut own = vec![];
        for (clip, head) in list {
            let (tr, i) = self.target(*clip)?;
            own.push((tr, i, *head));
            for x in self.edges(tr, i, *head, linked) {
                if !edges.contains(&x) {
                    edges.push(x)
                }
            }
        }
        let at = |e: &Ed, x: &Edge| if x.2 { e.c(x.0, x.1).start } else { e.c(x.0, x.1).end() };
        let Some(first) = own.first().copied() else { return Ok(vec![]) };
        let same = own.iter().all(|x| x.2 == first.2 && (at(self, x) == at(self, &first) || self.edges(first.0, first.1, first.2, linked).contains(x)));
        ensure!(same, "edits at different times, or starts and ends, cannot be extended with a ripple together: what follows would move twice; extend them one by one, or with mode=roll");
        let ask = self.snap(t - at(self, &first));
        let (lo, hi) = self.reach_all(&edges, true);
        let d = ask.clamp(lo, hi);
        if d.0 != 0 {
            self.check_locked_partners(edges.iter().map(|x| (x.0, x.1)))?;
            self.ripple_edges(&edges, d)?;
        }
        Ok(vec![(ask, d); list.len()])
    }
}
