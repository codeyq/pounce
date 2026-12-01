//! Media beside a cut, and transitions that need more of it than there is.
use super::source::{SLOP, handle_head, handle_tail};
use super::{set_transition, trim};
use crate::model::*;
use crate::transition::Missing;
use crate::{schemas, transition};
use pn_base::*;

/// Whole timeline frames of unused media at a cut. `None` = without end (stills, titles, frozen clips), or no clip there.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Room {
    /// Of the clip that comes, before its head.
    pub before: Option<i64>,
    /// Of the clip that leaves, after its tail.
    pub after: Option<i64>,
}
impl Room {
    /// Media at the head (tail) of a clip and what it touches.
    pub fn at(p: &Project, s: &Sequence, clip: Id, head: bool) -> Result<Room> {
        let (t, i, c) = s.find(clip).with_context(|| format!("no clip:{clip}"))?;
        let frames = |d: Time| (d < Time::SECOND * 86_400).then(|| s.rate.to_frame(d.max(Time::ZERO) + SLOP));
        let (left, right) =
            if head { (t.adjacent_prev(i).cloned(), Some(c.clone())) } else { (Some(c.clone()), t.adjacent_next(i).cloned()) };
        // only a cut between two clips uses media outside of them
        let both = left.is_some() && right.is_some();
        Ok(Room {
            before: right.filter(|_| both).and_then(|c| frames(handle_head(p, &c))),
            after: left.filter(|_| both).and_then(|c| frames(handle_tail(p, &c))),
        })
    }
    /// Frames that a transition of `n` lacks (before, after) the cut when `b` of them lie before it.
    pub fn lacks(&self, n: i64, b: i64) -> (i64, i64) {
        let over = |need: i64, have: Option<i64>| have.map_or(0, |h| (need - h).max(0));
        (over(b, self.before), over(n - b, self.after))
    }
    /// The longest transition without missing media, `b` frames of `n` before the cut.
    pub fn longest(&self, n: i64, align: f64) -> i64 {
        (1..=n.min(1 << 20)).rev().find(|n| self.lacks(*n, frames_before(*n, align)) == (0, 0)).unwrap_or(0)
    }
    /// The same, wherever the cut lies in it: (frames, of them before the cut). Near the asked place.
    pub fn best(&self, n: i64, align: f64) -> (i64, i64) {
        let most = |x: Option<i64>| x.unwrap_or(i64::MAX / 4);
        let n = n.min(most(self.before).saturating_add(most(self.after)));
        (n, frames_before(n, align).clamp((n - most(self.after)).max(0), most(self.before).min(n)))
    }
}
/// Frames of a transition that lie before its cut.
pub fn frames_before(n: i64, align: f64) -> i64 {
    (n as f64 * align.clamp(0.0, 1.0) + 1e-4).floor() as i64
}
/// The share before the cut that puts exactly `before` there, never less.
pub fn align_for(before: Time, dur: Time) -> f32 {
    if dur.0 <= 0 {
        return 0.5;
    }
    let a = (before.0 as f64 / dur.0 as f64) as f32;
    let a = if dur.mul_f64(a as f64) < before { a.next_up() } else { a };
    a.clamp(0.0, 1.0)
}
/// What becomes of a transition whose clips have too little media.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Short {
    /// It stays as it was asked for; this is shown instead.
    Show(Missing),
    /// As long as media lasts on both sides.
    Shorten,
    /// Moved over the cut first, and then shortened.
    Fit,
    /// The clips are trimmed until there is enough; what follows moves up.
    Trim,
    /// The cut stays a cut.
    Skip,
}
/// Sets a transition with regard to the media there is. The notes say what was changed; None: the cut was left as it is.
pub fn put_transition(
    p: &mut Project,
    seq: Id,
    clip: Id,
    head: bool,
    mut t: Transition,
    how: Short,
) -> Result<(Option<Transition>, Vec<String>)> {
    let s = p.seq(seq).context("no timeline")?.clone();
    let room = Room::at(p, &s, clip, head)?;
    let name = s.clip(clip).map_or(String::new(), |c| format!("'{}' ({})", c.name, if head { "head" } else { "tail" }));
    let rate = s.rate;
    let n = rate.to_frame_round(t.dur).max(1);
    let b = frames_before(n, t.align as f64);
    let (lb, la) = room.lacks(n, b);
    let mut notes = vec![];
    let short = (lb, la) != (0, 0);
    let lack = || {
        let mut v = vec![];
        if la > 0 {
            v.push(format!("{la} frames of the outgoing clip"))
        }
        if lb > 0 {
            v.push(format!("{lb} frames of the incoming clip"))
        }
        v.join(" and ")
    };
    let sch = schemas::transition(&t.kind);
    match how {
        Short::Show(m) => {
            // the choice is part of the transition also where nothing is missing now
            match sch.filter(|s| s.find("missing").is_some()) {
                Some(sch) if m != Missing::Freeze => t.params.set(sch, "missing", [m as usize as f32, 0.0, 0.0, 0.0], None)?,
                _ => t.params.reset("missing"),
            }
        }
        _ if !short => {}
        Short::Skip => return Ok((None, vec![format!("{name}: left as a cut, {} do not exist", lack())])),
        Short::Shorten | Short::Fit => {
            let (m, mb) = match how {
                Short::Shorten => {
                    let m = room.longest(n, t.align as f64);
                    (m, frames_before(m, t.align as f64))
                }
                _ => room.best(n, t.align as f64),
            };
            if m < 1 {
                return Ok((None, vec![format!("{name}: left as a cut, there is no media beside it")]));
            }
            if m < n {
                notes.push(format!("{name}: {m} of {n} frames, {} do not exist", lack()));
            }
            t.dur = rate.from_frame(m);
            if how == Short::Fit && mb != frames_before(m, t.align as f64) {
                notes.push(format!("{name}: {mb} frames before the cut and {} after it, where media is", m - mb));
                t.align = align_for(rate.from_frame(mb), t.dur);
            }
        }
        Short::Trim => {
            let left = if head { s.find(clip).and_then(|(k, i, _)| k.adjacent_prev(i).map(|c| c.id)) } else { Some(clip) };
            let right = if head { Some(clip) } else { s.find(clip).and_then(|(k, i, _)| k.adjacent_next(i).map(|c| c.id)) };
            let mut gone = 0;
            for (c, at_head, by) in [(left, false, la), (right, true, lb)] {
                let Some(c) = c.filter(|_| by > 0) else { continue };
                let d = rate.from_frame(if at_head { by } else { -by });
                let done = trim(p, seq, c, at_head, d, true, true)?;
                gone += rate.to_frame_round(done).abs();
            }
            notes.push(format!("{name}: {gone} frames trimmed for handles, what follows moved up"));
        }
    }
    let more = set_transition(p, seq, clip, head, Some(t))?;
    notes.extend(more);
    let c = p.seq(seq).and_then(|s| s.clip(clip).cloned()).context("clip")?;
    Ok((if head { c.head.clone() } else { c.tail.clone() }, notes))
}
/// Where the transition of an edit lives: the cut between two clips belongs to the head of the second one.
pub fn home_of(s: &Sequence, clip: Id, head: bool) -> (Id, bool) {
    match s.find(clip) {
        Some((t, i, _)) if !head => t.adjacent_next(i).map_or((clip, false), |n| (n.id, true)),
        _ => (clip, head),
    }
}
/// Words for what is shown where media is missing.
pub fn missing_word(t: &Transition) -> &'static str {
    match transition::Missing::of(t) {
        Missing::Freeze => "its edge frame is held",
        Missing::Bounce => "the frames beside it are shown again backwards",
        Missing::Repeat => "the frames beside it are shown again",
    }
}
