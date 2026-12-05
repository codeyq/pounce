//! Automation of tracks that follows the edits of their clips (`Sequence::automation_follows`): where a piece of sound goes, the automation over it goes with it. It is
//! looked at when an edit ends, whatever kind it is: pieces of the new timeline are found again in the old one by what they play.
use crate::automation::{after, before};
use crate::model::*;
use crate::params::*;
use pn_base::*;
use std::sync::Arc;

/// A part of a new track: [at, to) plays what was at `from`, so many times as fast (a hold is a value that stands still there).
struct Part {
    at: Time,
    to: Time,
    from: Time,
    rate: f64,
    hold: bool,
}
impl Part {
    /// Where the old curve is at a time of the part, and the other way round.
    fn old(&self, t: Time) -> Time {
        self.from + if self.rate == 1.0 { t - self.at } else { (t - self.at).mul_f64(self.rate) }
    }
    fn new(&self, t: Time) -> Time {
        self.at + if self.rate == 1.0 { t - self.from } else { (t - self.from).mul_f64(1.0 / self.rate) }
    }
}
fn speed(c: &Clip) -> f64 {
    if c.speed.is_finite() && c.speed > 0.0 { c.speed } else { 1.0 }
}
/// Where the source of a clip would begin on the timeline.
fn origin(c: &Clip) -> Time {
    c.start - Time((c.src_in.0 as f64 / speed(c)).round() as i64)
}
/// Times that are one for automation: a flick or two of rounding.
fn same(a: Time, b: Time) -> bool {
    (a - b).abs() <= Time(32)
}
/// How far the content of a clip of the new track has gone from where it was on the old one, and how many times as fast it is played now; None: it was not on it.
fn gone(n: &Clip, old: &Track) -> Option<(Time, f64)> {
    let like = |o: &&ClipRef| o.kind == n.kind && o.media == n.media && o.sequence == n.sequence && o.stream == n.stream && o.reverse == n.reverse && same(Time((speed(o) * 1e6) as i64), Time((speed(n) * 1e6) as i64));
    let plain = |c: &Clip| c.has_source() && !c.freeze && c.remap.len() < 2 && !c.reverse;
    // what it plays, within what another piece played
    let covers = |o: &Clip| o.src_in <= n.src_in + Time(32) && n.src_in + n.source_span() <= o.src_in + o.source_span() + Time(32);
    let by_itself = |o: &ClipRef| o.id == n.id;
    if let Some(o) = old.clips.iter().find(|o| by_itself(o)) {
        if !plain(n) || !plain(o) {
            return Some((n.start - o.start, 1.0));
        }
        let rate = speed(n) / speed(o);
        if (rate - 1.0).abs() > 1e-6 {
            // it is played faster or slower: from what was heard where its head is
            return Some((n.start - (o.start + (n.src_in - o.src_in).mul_f64(1.0 / speed(o))), rate));
        }
        // (a head that was trimmed stays with its sound, also where the time of it closed; a slip leaves the automation)
        let d = origin(n) - origin(o);
        return Some((if same(n.start, o.start) && same(n.dur, o.dur) { Time::ZERO } else { d }, 1.0));
    }
    if !plain(n) {
        return None;
    }
    old.clips.iter().filter(like).filter(|o| plain(o) && covers(o)).map(|o| origin(n) - origin(o)).min_by_key(|d| d.abs()).map(|d| (d, 1.0))
}
/// The parts of a new track, in order, from its beginning on; None: nothing has gone anywhere.
fn parts(old: &Track, new: &Track) -> Option<Vec<Part>> {
    let moves: Vec<(Time, Time, Time, f64)> = new.clips.iter().filter_map(|n| gone(n, old).map(|(d, k)| (n.start, n.end(), if same(d, Time::ZERO) { Time::ZERO } else { d }, k))).collect();
    if moves.iter().all(|m| m.2.0 == 0 && m.3 == 1.0) {
        return None;
    }
    let mut out: Vec<Part> = vec![];
    let mut push = |p: Part| {
        if p.to <= p.at {
            return;
        }
        match out.last_mut() {
            // goes on as before
            Some(l) if l.to == p.at && !l.hold && !p.hold && l.rate == p.rate && l.rate == 1.0 && same(l.from - l.at, p.from - p.at) => l.to = p.to,
            _ => out.push(p),
        }
    };
    let far = Time(i64::MAX / 8);
    // what lies in front of the first piece goes nowhere (time that was put in front of it stands still)
    let (first, mut shift) = (moves[0], Time::ZERO);
    let mut at = Time::ZERO;
    if first.2.0 > 0 {
        push(Part { at, to: first.0.min(first.0 - first.2).max(Time::ZERO), from: at, rate: 1.0, hold: false });
        at = (first.0 - first.2).max(Time::ZERO);
    }
    for (i, (a, b, d, rate)) in moves.iter().enumerate() {
        let (a, b) = (*a, *b);
        if i == 0 {
            // (pulled earlier: what was there is gone from the beginning on)
            push(Part { at, to: a, from: at, rate: 1.0, hold: first.2.0 > 0 });
        } else if a > at {
            // the gap between two pieces: what was after the first one, until the second one comes; a hole that was opened stands still at what was at its place
            let was = a - *d;
            let rest = was - (at - shift);
            let len = (a - at).min(rest.max(Time::ZERO));
            push(Part { at, to: at + len, from: at - shift, rate: 1.0, hold: false });
            push(Part { at: at + len, to: a, from: was, rate: 1.0, hold: true });
        }
        let part = Part { at: a, to: b, from: a - *d, rate: *rate, hold: false };
        at = b;
        shift = b - part.old(b);
        push(part);
    }
    push(Part { at, to: far, from: at - shift, rate: 1.0, hold: false });
    Some(out)
}
/// The keys of a curve that plays the parts.
fn played(old: &[Keyframe], parts: &[Part], discrete: bool) -> Vec<Keyframe> {
    let live: Vec<Keyframe> = old.iter().filter(|k| !k.off).copied().collect();
    if live.is_empty() {
        return old.to_vec();
    }
    let value = |t: Time| eval_keys(&live, t, discrete)[0];
    let far = Time(i64::MAX / 8);
    let key = |t: Time, v: f32| Keyframe::new(t, v).with(if discrete { Interp::Hold } else { Interp::Linear });
    let mut out: Vec<Keyframe> = vec![];
    for (i, p) in parts.iter().enumerate() {
        let from = value(p.from);
        if p.hold {
            out.push(key(p.at, from).with(Interp::Hold));
            continue;
        }
        // the curve from p.from on, up to where the part ends
        let upto = if p.to >= far { live.clone() } else { before(&live, p.old(p.to), discrete) };
        let inner: Vec<Keyframe> = if p.from.0 <= 0 && i == 0 { upto } else { after(&upto, p.from, discrete) };
        if i > 0 || p.from.0 > 0 {
            out.push(key(p.at, from).with(inner.first().filter(|_| !discrete).map_or(if discrete { Interp::Hold } else { Interp::Linear }, |_| Interp::Linear)));
        }
        out.extend(inner.iter().map(|k| Keyframe { t: p.new(k.t), ..*k }).filter(|k| k.t >= p.at && (p.to >= far || k.t < p.to)));
        // (the next part may begin with another value: what stands still behind the last key does so up to its end)
        let end = p.to - Time(1);
        if p.to < far && !discrete && out.last().is_some_and(|k| k.t < end && k.interp != Interp::Hold) {
            out.push(key(end, value(p.old(end))))
        }
    }
    out.sort_by_key(|k| k.t);
    out.dedup_by(|y, x| y.t == x.t);
    // keys that say what the line between their neighbours says
    let mut i = 1;
    while i + 1 < out.len() {
        let (a, b, c) = (out[i - 1], out[i], out[i + 1]);
        let line = a.v[0] + (c.v[0] - a.v[0]) * ((b.t - a.t).0 as f64 / (c.t - a.t).0.max(1) as f64) as f32;
        if !discrete && a.interp == Interp::Linear && b.interp == Interp::Linear && (b.v[0] - line).abs() < 1e-6 {
            out.remove(i);
        } else {
            i += 1;
        }
    }
    out
}
fn carry(p: &mut ParamSet, parts: &[Part]) {
    let todo: Vec<String> = p.iter().filter(|v| v.comps == 1 && v.keys.as_ref().is_some_and(|k| !k.is_empty())).map(|v| v.id.to_string()).collect();
    for id in todo {
        if !p.around(&id).stays() {
            continue;
        }
        let Some(k) = p.keys(&id).cloned() else { continue };
        let discrete = k.iter().all(|x| x.interp == Interp::Hold);
        let n = played(&k, parts, discrete);
        // (numbers have one list: what it does around them stays)
        if *n != **k && let Some(v) = p.held(&id) {
            v.keys = Some(Arc::new(n))
        }
    }
}
/// Carries the automation of tracks along with their clips. (What a caller asks of the curve is asked of the clip under it.)
pub(super) fn apply(old: &Sequence, new: &mut Sequence) {
    if !old.automation_follows || !new.automation_follows {
        return;
    }
    for t in &mut new.audio {
        let Some(o) = old.audio.iter().find(|o| o.id == t.id) else { continue };
        if Arc::ptr_eq(o, t) || o.clips == t.clips {
            continue;
        }
        let Some(p) = parts(o, t) else { continue };
        let x = Arc::make_mut(t);
        carry(&mut x.audio, &p);
        x.afx.iter_mut().for_each(|e| carry(&mut e.params, &p));
        x.feed.sends.iter_mut().for_each(|s| carry(&mut s.params, &p));
    }
}
/// The same at the end of several steps: what followed each of them follows all of them at once, from how it was before the first (`was`), so that what goes there and
/// back is as it was. Automation that was set meanwhile follows the last one (`old`).
pub(super) fn apply_since(was: &Sequence, old: &Sequence, new: &mut Sequence) {
    let same = |a: &Track, b: &Track| a.audio == b.audio && a.afx == b.afx && a.feed.sends == b.feed.sends;
    if std::ptr::eq(was, old) || !was.automation_follows || !old.automation_follows || !new.automation_follows {
        return apply(old, new);
    }
    let put = |t: &mut TrackRef, from: &Track| {
        if !same(t, from) {
            let t = Arc::make_mut(t);
            (t.audio, t.afx, t.feed.sends) = (from.audio.clone(), from.afx.clone(), from.feed.sends.clone())
        }
    };
    // what it is when it only follows
    let followed = |s: &Sequence| {
        let mut x = s.clone();
        x.audio.iter_mut().for_each(|t| was.track(t.id).into_iter().for_each(|o| put(t, o)));
        apply(was, &mut x);
        x
    };
    let (only, all) = (followed(old), followed(new));
    apply(old, new);
    for (t, a) in new.audio.iter_mut().zip(&all.audio) {
        if old.track(t.id).zip(only.track(t.id)).is_some_and(|(o, x)| same(o, x)) {
            put(t, a)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{self, *};
    use crate::schemas;
    const R: FrameRate = FrameRate::new(25, 1);
    fn s(x: f64) -> Time {
        Time::from_secs(x)
    }
    /// One audio track of clips (start, length, source in) of one recording, and its volume ridden all over it.
    fn kit(clips: &[(f64, f64, f64)], keys: &[(f64, f32)]) -> (Project, Id, Id) {
        let mut p = Project { next_id: 100, ..Default::default() };
        let media = p.add_media(MediaItem { name: "m".into(), path: "/m.wav".into(), info: MediaInfo { duration: s(600.0), audio: vec![AudioStream { sample_rate: 48000, channels: 2, duration: s(600.0), ..Default::default() }], ..Default::default() }, ..Default::default() });
        let mut t = Track { id: 60, kind: TrackKind::Audio, ..Default::default() };
        for (i, (a, l, src)) in clips.iter().enumerate() {
            t.clips.push(Arc::new(Clip { id: 61 + i as Id, media, start: s(*a), dur: s(*l), src_in: s(*src), ..Default::default() }));
        }
        t.audio.set_keys(schemas::track_audio(), "volume", keys.iter().map(|(x, v)| Keyframe::new(s(*x), *v)).collect()).unwrap();
        let id = p.add_sequence(Sequence { rate: R, automation_follows: true, audio: vec![Arc::new(t)], ..Default::default() });
        p.active_sequence = id;
        (p, id, 60)
    }
    fn vol(p: &Project, q: Id, t: Time) -> f32 {
        p.seq(q).unwrap().audio[0].audio.float(schemas::track_audio(), "volume", t)
    }
    /// The ride of the old project over what is heard in the new one: `map` is the old time of a new one.
    fn same_ride(old: &Project, new: &Project, q: Id, at: &[f64], map: impl Fn(f64) -> f64, what: &str) {
        for t in at {
            let (a, b) = (vol(old, q, s(map(*t))), vol(new, q, s(*t)));
            assert!((a - b).abs() < 0.02, "{what}: at {t} s it is {b}, it was {a} at {}", map(*t));
        }
    }
    const RIDE: &[(f64, f32)] = &[(0.0, 0.0), (3.0, -6.0), (5.0, 2.0), (9.0, -12.0), (14.0, -3.0), (20.0, -20.0), (26.0, 0.0)];
    #[test]
    fn what_is_ripple_deleted_takes_its_automation_along_and_pulls_the_rest() {
        let (p, q, tr) = kit(&[(0.0, 10.0, 0.0), (10.0, 10.0, 50.0)], RIDE);
        // two seconds out of the first clip
        let mut n = p.clone();
        edit::extract(&mut n, q, s(4.0), s(6.0), &[tr]).unwrap();
        same_ride(&p, &n, q, &[0.5, 3.9], |t| t, "before the cut");
        same_ride(&p, &n, q, &[4.5, 7.0, 7.9], |t| t + 2.0, "behind the cut");
        same_ride(&p, &n, q, &[8.5, 12.0, 17.9], |t| t + 2.0, "the next clip");
        same_ride(&p, &n, q, &[18.5, 20.0], |t| t + 2.0, "the tail");
        // without the option nothing of it happens
        let (mut off, q2, t2) = kit(&[(0.0, 10.0, 0.0), (10.0, 10.0, 50.0)], RIDE);
        off.seq_mut(q2).unwrap().automation_follows = false;
        let was = off.clone();
        edit::extract(&mut off, q2, s(4.0), s(6.0), &[t2]).unwrap();
        same_ride(&was, &off, q2, &[0.5, 4.5, 8.5, 18.5], |t| t, "off");
        assert_eq!(off.seq(q2).unwrap().audio[0].audio, was.seq(q2).unwrap().audio[0].audio);
    }
    #[test]
    fn time_that_is_put_in_stands_still() {
        let (p, q, tr) = kit(&[(0.0, 10.0, 0.0), (10.0, 10.0, 50.0)], RIDE);
        let mut n = p.clone();
        edit::insert_gap(&mut n, q, s(10.0), s(4.0)).unwrap();
        same_ride(&p, &n, q, &[0.5, 5.0, 9.9], |t| t, "in front of it");
        same_ride(&p, &n, q, &[10.5, 13.9], |_| 10.0 - 1e-6, "the hole stands still at what was there");
        same_ride(&p, &n, q, &[14.1, 16.0, 23.9], |t| t - 4.0, "behind it");
        let _ = tr;
    }
    /// Sound that is played faster or slower is as loud at each moment of it as it was; what follows takes its own along.
    #[test]
    fn a_clip_of_another_speed_takes_its_automation() {
        let (p, q, _) = kit(&[(0.0, 10.0, 4.0), (10.0, 10.0, 50.0)], RIDE);
        let id = p.seq(q).unwrap().audio[0].clips[0].id;
        for (k, len) in [(2.0, 5.0), (0.5, 20.0)] {
            let mut n = p.clone();
            edit::set_speed(&mut n, q, id, k, false, true, false, false).unwrap();
            same_ride(&p, &n, q, &[0.1, 0.3, 0.5, 0.7, 0.95].map(|x| x * len), |t| t * k, &format!("speed {k}"));
            same_ride(&p, &n, q, &[0.5, 4.0, 9.5].map(|x| x + len), |t| t - len + 10.0, &format!("speed {k}: the next clip"));
        }
    }
    #[test]
    fn a_clip_that_is_moved_takes_its_automation() {
        let (p, q, _) = kit(&[(0.0, 5.0, 0.0), (10.0, 5.0, 50.0), (20.0, 5.0, 80.0)], RIDE);
        let mut n = p.clone();
        let id = n.seq(q).unwrap().audio[0].clips[1].id;
        edit::move_clips(&mut n, q, &[id], s(3.0), 0, PlaceMode::Overwrite, false, false).unwrap();
        assert_eq!(n.seq(q).unwrap().audio[0].clips[1].start, s(13.0));
        same_ride(&p, &n, q, &[13.2, 15.0, 17.9], |t| t - 3.0, "the clip that moved");
        same_ride(&p, &n, q, &[0.5, 4.9], |t| t, "the one in front");
        same_ride(&p, &n, q, &[20.1, 24.9], |t| t, "the one behind");
        // and back again it is what it was
        edit::move_clips(&mut n, q, &[id], s(-3.0), 0, PlaceMode::Overwrite, false, false).unwrap();
        same_ride(&p, &n, q, &[0.5, 4.9, 10.2, 12.0, 14.9, 20.1, 24.9], |t| t, "back");
    }
    #[test]
    fn trims_and_slips_leave_it_where_it_is() {
        let (p, q, _) = kit(&[(0.0, 10.0, 0.0), (12.0, 8.0, 50.0)], RIDE);
        let id = p.seq(q).unwrap().audio[0].clips[1].id;
        for head in [true, false] {
            let mut n = p.clone();
            edit::trim(&mut n, q, id, head, if head { s(1.0) } else { s(-1.0) }, false, false).unwrap();
            same_ride(&p, &n, q, &[0.5, 9.0, 13.5, 18.0], |t| t, if head { "head" } else { "tail" });
        }
        let mut n = p.clone();
        edit::slip(&mut n, q, id, s(2.0), false).unwrap();
        same_ride(&p, &n, q, &[0.5, 9.0, 12.5, 18.0], |t| t, "slip");
        // a ripple trim pulls what is behind it
        let mut n = p.clone();
        let first = p.seq(q).unwrap().audio[0].clips[0].id;
        edit::trim(&mut n, q, first, false, s(-2.0), true, false).unwrap();
        same_ride(&p, &n, q, &[0.5, 7.5], |t| t, "in front of the ripple");
        same_ride(&p, &n, q, &[11.5, 15.0, 17.5], |t| t + 2.0, "behind the ripple");
    }
    /// Whatever is edited, every piece that is heard is ridden as it was ridden before: curves of all kinds, several edits.
    #[test]
    fn every_piece_is_ridden_as_it_was() {
        for (seed, interp) in [(1u64, Interp::Linear), (2, Interp::Bezier), (3, Interp::Hold), (4, Interp::Linear), (5, Interp::Bounce)] {
            let keys: Vec<(f64, f32)> = (0..20).map(|i| (i as f64 * 1.7, ((i * 37 + seed as i32) % 25) as f32 - 18.0)).collect();
            let (mut p, q, tr) = kit(&[(0.0, 8.0, 0.0), (8.0, 6.0, 40.0), (15.0, 9.0, 100.0), (26.0, 6.0, 200.0)], &keys);
            let t = p.seq_mut(q).unwrap();
            let a = &mut Arc::make_mut(&mut t.audio[0]).audio;
            let k: Vec<Keyframe> = a.keys("volume").unwrap().iter().map(|k| k.with(interp)).collect();
            a.set_keys(schemas::track_audio(), "volume", k).unwrap();
            let start = p.clone();
            let mut x = seed * 7919 + 5;
            let mut r = |n: i64| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((x >> 33) as i64).rem_euclid(n) };
            for step in 0..14 {
                let before = p.clone();
                let a = R.from_frame(r(700));
                match r(3) {
                    0 => drop(edit::extract(&mut p, q, a, a + R.from_frame(5 + r(60)), &[tr])),
                    1 => drop(edit::insert_gap(&mut p, q, a, R.from_frame(3 + r(40)))),
                    _ => {
                        let c = p.seq(q).unwrap().audio[0].clips.clone();
                        if let Some(k) = c.get(r(c.len() as i64) as usize) {
                            drop(edit::trim(&mut p, q, k.id, r(2) == 0, R.from_frame(r(20) - 10), r(2) == 0, false));
                        }
                    }
                }
                // every piece is found in the old timeline by what it plays, where it lies within one clip of it
                let (o, n) = (before.seq(q).unwrap(), p.seq(q).unwrap());
                for c in &n.audio[0].clips {
                    let Some((d, _)) = gone(c, &o.audio[0]) else { continue };
                    for f in [0.1, 0.35, 0.6, 0.9] {
                        let t = c.start + Time((c.dur.0 as f64 * f) as i64);
                        let was = t - d;
                        let inside = |tr: &Track, t: Time| tr.at(t).is_some();
                        if inside(&o.audio[0], was) {
                            let (u, v) = (vol(&before, q, was), vol(&p, q, t));
                            assert!((u - v).abs() < 0.06, "{seed} step {step} ({interp:?}): {v} at {:?}, it was {u} at {was:?}, gone by {d:?}", t);
                        }
                    }
                }
            }
            let _ = start;
        }
    }
    /// What is edited on a track without automation, on a track with the option off, or on another track: nothing of the curves is touched.
    #[test]
    fn nothing_else_is_touched() {
        let (p, q, tr) = kit(&[(0.0, 10.0, 0.0), (10.0, 10.0, 50.0)], RIDE);
        let mut n = p.clone();
        n.seq_mut(q).unwrap().audio.push(Arc::new(Track { id: 70, kind: TrackKind::Audio, ..Default::default() }));
        n.track_mut(q, 70).unwrap().audio.set_keys(schemas::track_audio(), "volume", vec![Keyframe::new(s(1.0), -3.0), Keyframe::new(s(8.0), -9.0)]).unwrap();
        let other = n.seq(q).unwrap().audio[1].audio.clone();
        edit::extract(&mut n, q, s(4.0), s(6.0), &[tr]).unwrap();
        // the other track follows the ripple by its sync lock, and has no clips: its curve is as it was
        assert_eq!(n.seq(q).unwrap().audio[1].audio, other);
    }
}
