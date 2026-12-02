//! Which part of its media a clip shows.
use super::primitives::unscale;
use super::source::SLOP;
use super::transaction::{Ed, Tr, all_or_nothing, tx};
use super::trim::trim;
use crate::model::*;
use pn_base::*;

/// The clip shows the source from `lo` to `hi` (media time), from where it starts, at its speed and in its direction; both are brought to source
/// frames and the length to whole frames of the timeline. Its tail gives way: what begins behind it moves (a ripple trim). Linked partners
/// show as much earlier or later and change as much. Keyframes and markers stay on their content. Refused, with what there is, when the media
/// of one of them does not reach; nothing is shortened. Returns how much longer the clip is.
pub fn set_source(p: &mut Project, seq: Id, clip: Id, lo: Time, hi: Time, linked: bool) -> Result<Time> {
    all_or_nothing(p, |p| {
        let (by, shrink, grow) = tx(p, seq, |e| plan(e, clip, lo, hi))?;
        // shorter before, longer after: in between nothing needs media that the result does not need
        tail(p, seq, clip, shrink, linked)?;
        tx(p, seq, |e| shift_source(e, clip, by, linked))?;
        tail(p, seq, clip, grow, linked)?;
        Ok(shrink + grow)
    })
}
/// Moves the tail by all of `d`, with everything behind it.
fn tail(p: &mut Project, seq: Id, clip: Id, d: Time, linked: bool) -> Result<()> {
    if d.0 == 0 {
        return Ok(());
    }
    let got = trim(p, seq, clip, false, d, true, linked)?;
    let name = p.seq(seq).and_then(|q| q.clip(clip)).map_or("", |c| &c.name);
    ensure!(
        got == d,
        "the end of '{name}' can only move by {} of {}: a linked clip has no more media, or would be shorter than a frame",
        got.clock(),
        d.clock()
    );
    Ok(())
}
/// How far the source moves (media time, of this clip), and by how much the tail goes in and out.
fn plan(e: &Ed, clip: Id, lo: Time, hi: Time) -> Result<(Time, Time, Time)> {
    let (tr, i) = e.target(clip)?;
    let c = e.c(tr, i);
    let src = e.src(tr, c);
    ensure!(c.has_source() && !src.still, "'{}' has no source range: it shows one picture, or none of a recording", c.name);
    ensure!(!c.freeze, "'{}' is a freeze frame: it has no source range, slip it to another frame", c.name);
    ensure!(c.remap.len() < 2, "'{}' is retimed: set it to 100 % first", c.name);
    let end = src.end.unwrap_or(Time::MAX / 4);
    let (lo, hi) = src.part(lo, hi, &c.name)?;
    // as a placed clip: the nearest whole number of frames that the media has
    let most = e.s.rate.to_frame(unscale(if c.reverse { hi } else { end - lo } + SLOP, c.speed));
    let n = e.s.rate.to_frame_round(e.snap(Time(((hi - lo).0 as f64 / c.speed).round() as i64))).max(1).min(most);
    ensure!(n > 0, "the source range of '{}' is shorter than one frame of this timeline", c.name);
    let d = e.frames(n) - c.dur;
    let (shrink, grow) = (d.min(Time::ZERO), d.max(Time::ZERO));
    // the source at the head stays where it is when the tail moves
    let now = scale_up(c.dur + shrink, c.speed);
    let head = if c.reverse { c.src_in - scale_up(shrink, c.speed) } else { c.src_in };
    let to = if c.reverse { hi - now } else { lo };
    Ok((to - head, shrink, grow))
}
/// Shows source that is later by `by` (media time of the named clip); partners by as much timeline time, at their speeds.
fn shift_source(e: &mut Ed, clip: Id, by: Time, linked: bool) -> Result<()> {
    let (tr, i) = e.target(clip)?;
    let mut all: Vec<(Tr, usize)> = vec![(tr, i)];
    if linked {
        all.extend(e.companions(tr, i).iter().map(|s| (s.tr, s.i)));
    }
    let speed = e.c(tr, i).speed;
    for (k, (tr, i)) in all.into_iter().enumerate() {
        let (c, src) = (e.c(tr, i), e.src(tr, e.c(tr, i)));
        if !c.has_source() || src.still || by.0 == 0 {
            continue;
        }
        // as much time of the timeline: exact where both run at one speed
        let d = if by.0 < 0 { -unscale(-by, speed) } else { unscale(by, speed) };
        let own = if c.speed == speed { by } else { Time((by.0 as f64 * (c.speed / speed)).round() as i64) };
        if c.remap.len() > 1 && !c.freeze {
            let (h, t) = src.room(c, SLOP);
            ensure!(d >= -h && d <= t, "'{}' on {} has not enough media for that", c.name, e.label(tr));
            let c = e.cm(tr, i);
            let (was, dur) = (c.key_origin, c.dur);
            c.key_origin += d;
            super::primitives::refresh_src_in(c);
            super::keys_go::go(c, was, dur);
            continue;
        }
        let to = c.src_in + own;
        if let Some(end) = src.end {
            let last = if c.freeze { src.rate.map_or(Time(1), |r| r.frame_dur()) } else { c.source_span() };
            ensure!(
                to >= -SLOP && to + last <= end + SLOP,
                "'{}' on {}{} has media from 0 to {}, {} to {} is asked for",
                c.name,
                e.label(tr),
                if k > 0 { ", which is linked," } else { "" },
                end.clock(),
                to.clock(),
                (to + last).clock()
            );
        }
        let to = src.settle(to, c).max(Time::ZERO);
        let c = e.cm(tr, i);
        let (was, dur) = (c.key_origin, c.dur);
        c.src_in = to;
        if !c.freeze {
            c.key_origin += if c.reverse { -d } else { d };
        }
        super::keys_go::go(c, was, dur);
    }
    Ok(())
}
