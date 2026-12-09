//! Two neighbours that change places.
use super::ripple::Moves;
use super::transaction::{Sel, Tr, tx};
use crate::model::*;
use pn_base::*;
use std::collections::HashSet;
use std::sync::Arc;

/// `b`, which begins where `a` ends, comes before it (or the other way round): what they hold goes along (linked partners, transitions, fades,
/// markers), as do clips of following tracks and markers that lie wholly over or under one of the two. Nothing else moves, nothing is cut and
/// nothing gets longer or shorter; where a partner would run into something, the two stay.
pub fn swap_clips(p: &mut Project, seq: Id, a: Id, b: Id, linked: bool) -> Result<()> {
    tx(p, seq, |e| {
        let (mut x, mut y) = (e.select(&[a], linked)?, e.select(&[b], linked)?);
        let own = |v: &[Sel], id: Id| v.iter().find(|s| s.id == id).map(|s| (s.tr, s.i)).context("no clip given");
        let (mut l, mut r) = (own(&x, a)?, own(&y, b)?);
        ensure!(l.0 == r.0, "swap needs two clips of one track");
        if l.1 > r.1 {
            (l, r, x, y) = (r, l, y, x);
        }
        let (c, d) = (e.c(l.0, l.1).clone(), e.c(r.0, r.1).clone());
        ensure!(r.1 == l.1 + 1 && c.end() == d.start, "swap needs two adjacent clips");
        ensure!(x.iter().all(|s| y.iter().all(|o| o.id != s.id)), "'{}' and '{}' are linked to each other: unlink them first", c.name, d.name);
        e.links = linked;
        e.check_locked_partners(x.iter().chain(&y).map(|s| (s.tr, s.i)))?;
        let (first, second): (HashSet<Id>, HashSet<Id>) = (x.iter().map(|s| s.id).collect(), y.iter().map(|s| s.id).collect());
        let (later, earlier) = (d.dur, Time::ZERO - c.dur);
        let (t0, t1, t2) = (c.start, d.start, d.end());
        let part = |id: Id| if first.contains(&id) { Some(later) } else { second.contains(&id).then_some(earlier) };
        // what lies wholly over or under one of them
        let beside = |from: Time, to: Time| match () {
            _ if from >= t0 && to <= t1 => later,
            _ if from >= t1 && to <= t2 => earlier,
            _ => Time::ZERO,
        };
        // (sound may last parts of a frame; pictures and captions go by whole ones)
        let rate = e.s.rate;
        let whole = move |tr: Tr, d: Time| if tr.0 == TrackKind::Audio { d } else { rate.snap(d) };
        let by = |tr: Tr, k: &Clip| whole(tr, part(k.id).unwrap_or_else(|| beside(k.start, k.end())));
        let mut tracks: Vec<Tr> = x.iter().chain(&y).map(|s| s.tr).collect();
        tracks.sort_by_key(|t| (t.0 as u8, t.1));
        tracks.dedup();
        let mut moves: Vec<(Tr, Moves)> = vec![];
        for tr in &tracks {
            e.unlocked(*tr)?;
            let of = |f: &dyn Fn(&Clip) -> Time| -> Moves { e.t(*tr).clips.iter().enumerate().map(|(i, k)| (i, f(k))).filter(|m| m.1.0 != 0).collect() };
            let alone = of(&|k| whole(*tr, part(k.id).unwrap_or_default()));
            let all = if e.follows(*tr) { of(&|k| by(*tr, k)) } else { alone.clone() };
            let go = if e.apart(*tr, &all, false) { all } else { alone };
            // (captions go with their clips and stop nothing: G-97 h)
            let text = tr.0 == TrackKind::Subtitle && l.0.0 != TrackKind::Subtitle;
            ensure!(text || e.apart(*tr, &go, false), "'{}' and '{}' cannot be swapped: there is no room for what is linked to them on {}", c.name, d.name, e.label(*tr));
            moves.push((*tr, go));
        }
        let others = e.followers(&tracks, &[t0, t1, t2], &by, false);
        e.shift_clips(others)?;
        // (as if a hand had put the second one before the first, which goes along with that: what lies over them likewise)
        let goes = |m: &mut (Id, Time)| m.1.0 > 0;
        e.went.along.iter_mut().for_each(|l| l.1.retain_mut(goes));
        for (tr, m) in moves {
            let t = e.tm(tr);
            let along = m.iter().filter(|m| m.1.0 > 0).map(|m| (t.clips[m.0].id, m.1)).collect();
            m.into_iter().for_each(|(i, d)| Arc::make_mut(&mut t.clips[i]).start += d);
            t.clips.sort_by_key(|c| c.start);
            let id = t.id;
            e.went.along.push((id, along));
            if tr.0 == TrackKind::Subtitle && l.0.0 != TrackKind::Subtitle {
                e.part_captions(tr)?
            }
        }
        e.went.marks = true;
        let rides: Vec<Id> = e.s.markers.iter().filter(|m| beside(m.t, m.t + m.dur.max(Time(1))).0 < 0).map(|m| m.id).collect();
        e.went.rides.extend(rides);
        e.s.markers.iter_mut().for_each(|m| m.t += rate.snap(beside(m.t, m.t + m.dur.max(Time(1)))));
        Ok(())
    })
}
