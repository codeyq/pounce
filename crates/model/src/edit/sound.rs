//! Sound between frames. A clip on an audio track may begin at any time (`validate`): it is moved, or its content is slipped under fixed
//! edges, by less than a frame.
use super::source::SLOP;
use super::primitives::{fresh_ids, trim_head, trim_tail};
use super::transaction::{Ed, Sel, Tr, tx};
use crate::model::*;
use pn_base::*;
use std::sync::Arc;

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
                    let (was, dur) = (c.key_origin, c.dur);
                    c.key_origin -= d;
                    super::keys_go::go(c, was, dur);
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
/// A part of a clip of sound: what of the timeline it fills, on which track, and the fades that overlap the parts beside it (linear: two that overlap are
/// together what was there).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SoundPart {
    pub from: Time,
    pub to: Time,
    pub track: Id,
    pub fade_in: Time,
    pub fade_out: Time,
}
/// Divides a clip of sound into parts on other tracks, which may overlap by their fades. Each plays what the clip played there; the first one is the clip
/// itself, all of them stay in its group. Returns their ids.
pub fn sound_parts(p: &mut Project, seq: Id, clip: Id, parts: &[SoundPart]) -> Result<Vec<Id>> {
    ensure!(!parts.is_empty(), "no parts");
    tx(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        ensure!(tr.0 == TrackKind::Audio, "'{}' on {} is not sound", e.c(tr, i).name, e.label(tr));
        let c = e.c(tr, i).clone();
        let src = e.src(tr, &c);
        e.tm(tr).clips.remove(i);
        let mut out = vec![];
        for (k, x) in parts.iter().enumerate() {
            let (a, b) = (x.from.max(c.start), x.to.min(c.end()));
            ensure!(a < b, "a part from {} to {} is not inside '{}'", e.tc(x.from), e.tc(x.to), c.name);
            let mut n = c.clone();
            if k > 0 {
                fresh_ids(e.p, &mut n);
            }
            let (at, until) = (n.local_time(a), n.local_time(b));
            n.markers = c.markers.iter().filter(|m| (k == 0 || m.t >= at) && (k + 1 == parts.len() || m.t < until)).cloned().collect();
            // (the edge first that the other one counts from)
            trim_tail(&mut n, b - c.end(), &src);
            trim_head(&mut n, a - c.start, &src);
            let (first, last) = (a == c.start, b == c.end());
            // its own fades go on in it as after a cut, also one that is longer than it; where it overlaps another part it has that fade (and the caller sees to
            // what of its own goes on in there)
            let (mut rise, mut fall) = (c.fades_behind(a)[0], c.fades_before(b)[1]);
            if first {
                rise = (c.fade_in, c.fade_in_part)
            } else {
                n.head = None;
                if x.fade_in.0 > 0 {
                    rise = (x.fade_in, Beyond::default());
                    n.audio.set_f(crate::schemas::clip_audio(), "fade_in_curve", 0.0)?;
                }
            }
            if last {
                fall = (c.fade_out, c.fade_out_part)
            } else {
                n.tail = None;
                if x.fade_out.0 > 0 {
                    fall = (x.fade_out, Beyond::default());
                    n.audio.set_f(crate::schemas::clip_audio(), "fade_out_curve", 0.0)?;
                }
            }
            // of one that is longer as much is in it as there is room for
            let over = |(t, x): (Time, Beyond), room: Time, rises: bool| {
                let room = room.max(Time::ZERO);
                let rest = (t - room).max(Time::ZERO);
                (t - rest, if rises { Beyond { after: x.after + rest, ..x } } else { Beyond { before: x.before + rest, ..x } })
            };
            let (xin, xout) = (if first { Time::ZERO } else { x.fade_in }, if last { Time::ZERO } else { x.fade_out });
            if xin.0 == 0 {
                rise = over(rise, n.dur - fall.0.min(if last { n.dur } else { xout }), true)
            }
            if xout.0 == 0 {
                fall = over(fall, n.dur - rise.0, false)
            }
            n.set_fades([rise, fall]);
            let to = e.track(x.track)?;
            e.unlocked(to)?;
            ensure!(to.0 == TrackKind::Audio, "{} is no audio track", e.label(to));
            let at = e.t(to).clips.partition_point(|o| o.start < n.start);
            let clear = (at == 0 || e.t(to).clips[at - 1].end() <= n.start) && e.t(to).clips.get(at).is_none_or(|o| o.start >= n.end());
            ensure!(clear, "there is sound on {} at {} already", e.label(to), e.tc(n.start));
            out.push(n.id);
            e.tm(to).clips.insert(at, Arc::new(n));
        }
        Ok(out)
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
