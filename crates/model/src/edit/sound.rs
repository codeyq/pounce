//! Sound between frames. A clip on an audio track may begin at any time (`validate`): it is moved, or its content is slipped under fixed
//! edges, by less than a frame.
use super::source::SLOP;
use super::primitives::{trim_head, trim_tail};
use super::transaction::{Ed, Sel, Tr, tx};
use crate::model::*;
use pn_base::*;

/// How sound gets to another place.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SoundBy {
    /// The clip moves with its edges.
    Move,
    /// The edges stay, what is heard between them moves.
    Slip,
    /// One edge moves, what is heard stays where it is.
    Head,
    Tail,
    /// The cut with the clip before it: the one ends and the other begins there.
    Roll,
}
/// Moves what is heard in clips on audio tracks by any amount (> 0 = later), without their linked partners. Limited by the neighbours and the
/// start of the timeline (move) or by the media (slip): the amount applied is returned.
pub fn nudge_sound(p: &mut Project, seq: Id, clips: &[Id], by: Time, how: SoundBy) -> Result<Time> {
    tx(p, seq, |e| {
        e.links = false;
        let sel = e.select(clips, false)?;
        for s in &sel {
            let c = e.c(s.tr, s.i);
            ensure!(s.tr.0 == TrackKind::Audio, "'{}' on {} is not sound: pictures move by whole frames", c.name, e.label(s.tr));
            if how == SoundBy::Slip {
                ensure!(c.has_source() && !c.freeze && c.remap.len() < 2, "'{}' has a speed ramp or no source: move it instead of slipping it", c.name);
            }
        }
        if matches!(how, SoundBy::Head | SoundBy::Tail | SoundBy::Roll) {
            return edges(e, &sel, by, how);
        }
        let picked = |tr, i| sel.iter().any(|s| s.tr == tr && s.i == i);
        let (mut lo, mut hi) = (-Time::MAX, Time::MAX);
        for s in &sel {
            let (c, t) = (e.c(s.tr, s.i), e.t(s.tr));
            match how {
                SoundBy::Move => {
                    let before = if s.i == 0 { Some(Time::ZERO) } else { (!picked(s.tr, s.i - 1)).then(|| t.clips[s.i - 1].end()) };
                    if let Some(b) = before {
                        lo = lo.max(b - c.start);
                    }
                    if let Some(n) = t.clips.get(s.i + 1).filter(|_| !picked(s.tr, s.i + 1)) {
                        hi = hi.min(n.start - c.end());
                    }
                }
                SoundBy::Slip => {
                    let (h, t) = e.src(s.tr, c).room(c, SLOP);
                    // later sound needs media in front of what is heard first
                    (lo, hi) = (lo.max(-t), hi.min(h));
                }
                _ => {}
            }
        }
        let d = by.clamp(lo.min(Time::ZERO), hi.max(Time::ZERO));
        if d.0 == 0 {
            return Ok(d);
        }
        for s in sel {
            let src = e.src(s.tr, e.c(s.tr, s.i));
            let c = e.cm(s.tr, s.i);
            match how {
                SoundBy::Move => c.start += d,
                SoundBy::Slip => {
                    let by = if d.0 > 0 { -scale_up(d, c.speed) } else { scale_up(-d, c.speed) };
                    c.src_in = (c.src_in + if c.reverse { -by } else { by }).max(src.start).max(Time::ZERO);
                    c.key_origin -= d;
                }
                _ => {}
            }
        }
        Ok(d)
    })
}
/// Edges of sound, to any time: as far as there is media and room, and at least a frame of the clip is left.
fn edges(e: &mut Ed, sel: &[Sel], by: Time, how: SoundBy) -> Result<Time> {
    // (track, clip, head?)
    let mut all: Vec<(Tr, usize, bool)> = vec![];
    for s in sel {
        if how == SoundBy::Roll {
            let name = e.c(s.tr, s.i).name.clone();
            ensure!(e.t(s.tr).adjacent_prev(s.i).is_some(), "no clip ends where '{name}' begins: there is no cut to roll");
            all.push((s.tr, s.i - 1, false));
        }
        all.push((s.tr, s.i, how != SoundBy::Tail));
    }
    let (mut lo, mut hi) = (-Time::MAX, Time::MAX);
    for (tr, i, head) in &all {
        let (c, t) = (e.c(*tr, *i), e.t(*tr));
        let (h, tail) = e.src(*tr, c).room(c, SLOP);
        let shrink = (c.dur - e.fd()).max(Time::ZERO);
        // the other side of a cut that rolls makes room
        let (free, gap) = if *head {
            (*i > 0 && all.contains(&(*tr, i - 1, false)), if *i == 0 { c.start } else { c.start - t.clips[i - 1].end() })
        } else {
            (all.contains(&(*tr, i + 1, true)), t.clips.get(i + 1).map_or(Time::MAX, |n| n.start - c.end()))
        };
        let room = if *head { h } else { tail };
        let room = if free { room } else { room.min(gap) };
        let (a, b) = if *head { (-room, shrink) } else { (-shrink, room) };
        (lo, hi) = (lo.max(a), hi.min(b));
    }
    let d = by.clamp(lo.min(Time::ZERO), hi.max(Time::ZERO));
    if d.0 != 0 {
        for (tr, i, head) in all {
            let src = e.src(tr, e.c(tr, i));
            let c = e.cm(tr, i);
            if head { trim_head(c, d, &src) } else { trim_tail(c, d, &src) }
        }
    }
    Ok(d)
}
/// Edges of sound that lie between frames go to the nearest frame, or to the other one where there is no media or no room; what is heard stays where it
/// is. The clips that changed.
pub fn whole_frames(p: &mut Project, seq: Id, clips: &[Id]) -> Result<Vec<Id>> {
    tx(p, seq, |e| {
        e.links = false;
        let sel = e.select(clips, false)?;
        for s in &sel {
            let c = e.c(s.tr, s.i);
            ensure!(s.tr.0 == TrackKind::Audio, "'{}' on {} is not sound: pictures are on frames", c.name, e.label(s.tr));
        }
        let mut changed = vec![];
        // what stands in the way of an edge may be another one that goes away: the other frame only where the nearest one cannot be reached at all
        for pass in 0..4 {
            for s in &sel {
                for head in [true, false] {
                    let (c, t) = (e.c(s.tr, s.i), e.t(s.tr));
                    let at = if head { c.start } else { c.end() };
                    let down = e.s.rate.snap_down(at);
                    if down == at {
                        continue;
                    }
                    let up = down + e.fd();
                    let (h, tail) = e.src(s.tr, c).room(c, SLOP);
                    let gap = if head {
                        if s.i == 0 { c.start } else { c.start - t.clips[s.i - 1].end() }
                    } else {
                        t.clips.get(s.i + 1).map_or(Time::MAX, |n| n.start - c.end())
                    };
                    let near = e.snap(at);
                    let fits = |to: Time| {
                        let d = to - at;
                        let (grows, room) = if head { (d.0 < 0, h) } else { (d.0 > 0, tail) };
                        if grows { d.abs() <= room.min(gap) } else { c.dur - d.abs() >= e.fd() / 2 }
                    };
                    let other = Some(if near == down { up } else { down }).filter(|_| pass > 1);
                    let Some(to) = Some(near).into_iter().chain(other).find(|x| fits(*x)) else { continue };
                    let (d, id) = (to - at, c.id);
                    let src = e.src(s.tr, c);
                    let c = e.cm(s.tr, s.i);
                    if head { trim_head(c, d, &src) } else { trim_tail(c, d, &src) }
                    if !changed.contains(&id) {
                        changed.push(id)
                    }
                }
            }
        }
        Ok(changed)
    })
}
/// The nearest sample.
pub fn on_sample(rate: u32, t: Time) -> Time {
    let r = rate.max(1) as i64;
    Time::from_scale(t.to_scale(r), r)
}
/// How far a time is from the nearest frame, in samples (> 0: behind it).
pub fn between_frames(s: &Sequence, t: Time) -> i64 {
    (t - s.rate.snap(t)).to_scale(s.sample_rate.max(1) as i64)
}
/// Where the source of a clip would begin on the timeline: clips of the same recording that agree in it are in sync. None: no constant speed.
pub fn sync_origin(c: &Clip) -> Option<Time> {
    (c.has_source() && !c.freeze && c.remap.len() < 2 && !c.reverse).then(|| c.start - Time((c.src_in.0 as f64 / c.speed.abs().max(1e-9)).round() as i64))
}
/// How much later each sound is than the picture it is linked with, for clips of one recording at the same speed; those in sync are left out.
pub fn out_of_sync(s: &Sequence) -> Vec<(Id, Id, Time)> {
    let mut out = vec![];
    for v in s.video.iter().flat_map(|t| &t.clips).filter(|c| c.link != 0 && c.media != 0) {
        for a in s.audio.iter().flat_map(|t| &t.clips).filter(|a| a.link == v.link && a.media == v.media && a.speed == v.speed && a.start < v.end() && v.start < a.end()) {
            if let (Some(x), Some(y)) = (sync_origin(v), sync_origin(a)) {
                let d = y - x;
                if d.abs() > SLOP {
                    out.push((v.id, a.id, d));
                }
            }
        }
    }
    out
}
