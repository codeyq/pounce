//! One length for many clips: their use of the source changes, or their speed.
use super::transaction::{all_or_nothing, share};
use super::{expand_linked, handle_tail, set_speed, trim};
use crate::model::*;
use pn_base::*;
use std::collections::HashSet;

/// What a clip's length becomes.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Length {
    To(Time),
    By(Time),
}
/// How it gets there.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LengthBy {
    /// The tail moves; the speed stays.
    Trim,
    /// The same source range at another speed.
    Speed,
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LengthSet {
    pub clip: Id,
    pub was: Time,
    pub now: Time,
    /// What was asked for.
    pub want: Time,
}
/// Sets the length of clips and of their linked partners, all or nothing. A clip that cannot get there makes the whole edit fail, with every
/// such clip and what it can have; with `clamp` it gets as close as it can (`LengthSet::now`). Ripple moves what follows.
pub fn set_lengths(p: &mut Project, seq: Id, clips: &[Id], len: Length, by: LengthBy, ripple: bool, linked: bool, clamp: bool) -> Result<Vec<LengthSet>> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
    ensure!(!clips.is_empty(), "no clips given");
    // a pair is one thing: the first named of each link stands for it, with the ones that begin and end with it
    let (mut seen, mut heads): (HashSet<Id>, Vec<Clip>) = (HashSet::new(), vec![]);
    for id in clips {
        let c = s.clip(*id).with_context(|| format!("no clip with id {id}"))?;
        if seen.insert(*id) {
            if linked {
                seen.extend(expand_linked(&s, &[*id]).into_iter().filter(|x| s.clip(*x).is_some_and(|x| (x.start, x.dur) == (c.start, c.dur))));
            }
            heads.push(Clip::clone(c));
        }
    }
    // from the last to the first: what an earlier one moves has its length already
    heads.sort_by_key(|c| std::cmp::Reverse(c.start));
    let frames = |t: Time| s.rate.to_frame_round(t);
    all_or_nothing(p, |p| {
        let (mut out, mut bad) = (vec![], vec![]);
        for c in &heads {
            let want = s.rate.snap(match len {
                Length::To(t) => t,
                Length::By(d) => c.dur + d,
            });
            if want < s.rate.frame_dur() {
                ensure!(clamp, "'{}' would be {} frames long: a clip keeps at least one frame", c.name, frames(want));
            }
            let want_at_least = want.max(s.rate.frame_dur());
            let mut now = c.dur;
            if want_at_least != c.dur {
                match by {
                    LengthBy::Trim => {
                        let mut draft = p.clone();
                        let d = trim(&mut draft, seq, c.id, false, want_at_least - c.dur, ripple, linked)?;
                        now = c.dur + d;
                        if now == want_at_least || clamp {
                            *p = draft;
                        } else {
                            let room = handle_tail(p, c);
                            let why = if room < want_at_least - c.dur { "its media end there" } else { "the next clip is there (ripple moves it)" };
                            bad.push(format!("'{}' clip:{} can be at most {} frames long, {why}", c.name, c.id, frames(now)));
                        }
                    }
                    LengthBy::Speed => {
                        ensure!(c.remap.len() < 2 && !c.freeze, "'{}' has a speed ramp or is frozen: its length follows from that, reset its speed or keep the speed", c.name);
                        let speed = c.speed.abs() * c.dur.0 as f64 / want_at_least.0 as f64;
                        let mut draft = p.clone();
                        match set_speed(&mut draft, seq, c.id, speed, c.reverse, ripple, false, linked) {
                            Ok(()) => {
                                now = draft.seq(seq).and_then(|s| s.clip(c.id)).map_or(now, |c| c.dur);
                                if now == want_at_least || clamp {
                                    *p = draft;
                                } else {
                                    bad.push(format!("'{}' clip:{} would be {} frames long", c.name, c.id, frames(now)));
                                }
                            }
                            Err(e) => bad.push(format!("'{}' clip:{}: {e:#}", c.name, c.id)),
                        }
                    }
                }
            }
            out.push(LengthSet { clip: c.id, was: c.dur, now, want });
        }
        ensure!(bad.is_empty(), "nothing was changed: {}", bad.join("; "));
        out.reverse();
        share(p, &s);
        Ok(out)
    })
}
