//! Multicam timelines taken apart where nothing was recorded, and timelines or compound clips made into multicam ones (multi-split-gaps). Both
//! work on copies (`duplicate_sequence`): what was there stays as it was, with every grade, trim and marker; the copies have new numbers.
use super::nest::duplicate_sequence;
use super::transaction::all_or_nothing;
use crate::model::*;
use pn_base::*;
use std::sync::Arc;

/// The time of a day by timecode: where it begins again at 00:00:00:00. (Frames that a rate counts as fewer than there are, as 23.976 does, take longer than a day.)
pub fn day_of_timecode(rate: FrameRate, drop: bool) -> Time {
    let n = rate.nominal();
    // (drop frame leaves out two labels of thirty in nine of ten minutes)
    let out = if drop && rate.den == 1001 && n % 30 == 0 { n / 15 * 9 * 144 } else { 0 };
    rate.from_frame(n * 86400 - out)
}
/// Where something is recorded on a timeline, as stretches in order; two stretches lie at least `gap` apart (a shorter pause belongs to them).
pub fn recorded_stretches(s: &Sequence, gap: Time) -> Vec<(Time, Time)> {
    let mut spans: Vec<(Time, Time)> = s.video.iter().chain(&s.audio).flat_map(|t| &t.clips).filter(|c| c.dur.0 > 0).map(|c| (c.start, c.end())).collect();
    spans.sort();
    let mut out: Vec<(Time, Time)> = vec![];
    for (a, b) in spans {
        match out.last_mut() {
            Some(l) if a - l.1 < gap => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}
/// Everything that is set over time on a timeline, its tracks and its buses goes `by` later: levels, effects, grade and sizing, styles of captions.
fn set_later(s: &mut Sequence, by: Time) {
    let fx = |v: &mut Vec<Effect>| v.iter_mut().for_each(|f| *f = super::kept::later(f, by));
    let sends = |f: &mut crate::mixing::Feed| f.sends.iter_mut().for_each(|x| x.params.map_key_times(|t| t + by));
    for t in s.tracks_mut().map(Arc::make_mut) {
        t.audio.map_key_times(|k| k + by);
        t.style.map_key_times(|k| k + by);
        sends(&mut t.feed);
        [&mut t.afx, &mut t.fx].into_iter().for_each(fx)
    }
    for b in s.buses.iter_mut().map(Arc::make_mut) {
        b.audio.map_key_times(|k| k + by);
        sends(&mut b.feed);
        fx(&mut b.afx)
    }
    s.vcas.iter_mut().for_each(|v| v.params.map_key_times(|k| k + by));
    s.master.map_key_times(|k| k + by);
    s.sizing.map_key_times(|k| k + by);
    [&mut s.master_fx, &mut s.fx].into_iter().for_each(fx);
    if let Some(g) = &mut s.grade {
        Arc::make_mut(g).nodes.iter_mut().for_each(|n| *n = super::grade::node_later(n, by))
    }
}
/// One copy of a multicam timeline for every stretch in which something was recorded, with what lies in it: from time 0, its timecode where
/// the stretch began. Angles keep their order; one that recorded nothing in a stretch is left out of that copy. Returns (copy, from, to, angles
/// that are kept, by their number in the original).
pub fn split_at_gaps(p: &mut Project, id: Id, gap: Time) -> Result<Vec<(Id, Time, Time, Vec<usize>)>> {
    let s = p.seq(id).with_context(|| format!("no timeline with id {id}"))?.clone();
    ensure!(s.multicam, "'{}' is not a multicam timeline: multicam(op=from_timeline) makes one", s.name);
    ensure!(gap > Time::ZERO, "a gap is longer than nothing");
    let parts = recorded_stretches(&s, gap);
    ensure!(!parts.is_empty(), "nothing is recorded in '{}'", s.name);
    ensure!(
        parts.len() > 1,
        "'{}' has no gap of {} or more in which no angle recorded: it stays one multicam clip (a smaller gap finds shorter pauses)",
        s.name,
        gap.clock()
    );
    let n = super::multicam::angles(&s);
    all_or_nothing(p, |p| {
        let mut out = vec![];
        for (k, (from, to)) in parts.iter().enumerate() {
            let shift = s.rate.snap_down(*from);
            let copy = duplicate_sequence(p, id, &format!("{} {}", s.name, k + 1))?;
            let mut q = (**p.seq(copy).context("copy")?).clone();
            let mut kept = vec![];
            for i in 0..n {
                let any = [TrackKind::Video, TrackKind::Audio].iter().any(|kind| q.list(*kind).get(i).is_some_and(|t| t.clips.iter().any(|c| c.start >= *from && c.end() <= *to)));
                if any {
                    kept.push(i)
                }
            }
            for kind in [TrackKind::Video, TrackKind::Audio] {
                let list = q.list_mut(kind);
                let mut i = 0;
                list.retain(|_| {
                    i += 1;
                    kept.contains(&(i - 1))
                });
                for t in list.iter_mut() {
                    let t = Arc::make_mut(t);
                    t.clips.retain(|c| c.start >= *from && c.end() <= *to);
                    for c in &mut t.clips {
                        Arc::make_mut(c).start -= shift;
                    }
                }
            }
            q.markers.retain(|m| m.t >= *from && m.t < *to);
            q.markers.iter_mut().for_each(|m| m.t -= shift);
            q.comments.retain(|m| m.t >= *from && m.t < *to);
            q.comments.iter_mut().for_each(|m| m.t -= shift);
            set_later(&mut q, Time::ZERO - shift);
            // (behind midnight the clock has begun again)
            q.start_tc += shift;
            let day = day_of_timecode(q.rate, q.drop_frame);
            while q.start_tc >= day {
                q.start_tc -= day
            }
            if let Some(a) = kept.iter().position(|i| *i == s.sound_angle as usize) {
                q.sound_angle = a as u32
            } else {
                q.sound_angle = 0
            }
            // marks of the whole timeline are of the original
            (q.mark_in, q.mark_out, q.sound_in, q.sound_out) = (None, None, None, None);
            p.sequences.insert(copy, Arc::new(q));
            out.push((copy, *from, *to, kept));
        }
        Ok(out)
    })
}
/// A multicam copy of a timeline: every video track with something on it is an angle, with the sound that is linked to its pictures; sound that
/// belongs to no picture is an angle of each track it lies on. Times stay as they are.
pub fn multicam_of_timeline(p: &mut Project, id: Id, name: &str) -> Result<Id> {
    let s = p.seq(id).with_context(|| format!("no timeline with id {id}"))?.clone();
    ensure!(!s.multicam, "'{}' is a multicam timeline already", s.name);
    let name = if name.is_empty() { format!("{} multicam", s.name) } else { name.to_string() };
    all_or_nothing(p, |p| {
        let copy = duplicate_sequence(p, id, &name)?;
        let mut q = (**p.seq(copy).context("copy")?).clone();
        let mut sound: Vec<ClipRef> = q.audio.iter().flat_map(|t| t.clips.clone()).collect();
        let named = |t: &Track, k: usize, kind: &str| if t.name.is_empty() { format!("{kind}{}", k + 1) } else { t.name.clone() };
        let (mut video, mut audio) = (vec![], vec![]);
        for (k, t) in q.video.iter().enumerate().filter(|(_, t)| !t.clips.is_empty()) {
            let links: Vec<Id> = t.clips.iter().map(|c| c.link).filter(|l| *l != 0).collect();
            let mut mine: Vec<ClipRef> = vec![];
            sound.retain(|c| {
                let ours = c.link != 0 && links.contains(&c.link);
                if ours {
                    mine.push(c.clone())
                }
                !ours
            });
            mine.sort_by_key(|c| c.start);
            for w in mine.windows(2) {
                ensure!(
                    w[0].end() <= w[1].start,
                    "'{}' and '{}' are both sound of the pictures of {} at {}: an angle has one track of sound; unlink one of them first",
                    w[0].name,
                    w[1].name,
                    named(t, k, "V"),
                    w[1].start.clock()
                );
            }
            let name = named(t, k, "V");
            video.push(Arc::new(Track { id: t.id, kind: TrackKind::Video, name: name.clone(), clips: t.clips.clone(), ..(**t).clone() }));
            // with the level and the effects of the track that most of it lay on; that track itself where all of it goes here
            let home = q.audio.iter().max_by_key(|t| t.clips.iter().filter(|c| mine.iter().any(|m| m.id == c.id)).count());
            let like = home.filter(|_| !mine.is_empty()).map(|h| if h.clips.iter().all(|c| mine.iter().any(|m| m.id == c.id)) { Track::clone(h) } else { super::whole::settings(p, h, Time::ZERO) });
            let like = like.unwrap_or_else(|| Track { id: p.new_id(), ..Default::default() });
            audio.push(Arc::new(Track { kind: TrackKind::Audio, name, clips: mine, ..like }));
        }
        // sound of nobody's pictures: an angle of its own for each track
        for (k, t) in q.audio.iter().enumerate() {
            let rest: Vec<ClipRef> = t.clips.iter().filter(|c| sound.iter().any(|x| x.id == c.id)).cloned().collect();
            if rest.is_empty() {
                continue;
            }
            let name = named(t, k, "A");
            video.push(Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, name: name.clone(), ..Default::default() }));
            let all = rest.len() == t.clips.len();
            let like = if all { Track::clone(t) } else { super::whole::settings(p, t, Time::ZERO) };
            audio.push(Arc::new(Track { kind: TrackKind::Audio, name, clips: rest, ..like }));
        }
        ensure!(!video.is_empty(), "'{}' has nothing on it to be an angle", s.name);
        ensure!(video.len() <= super::multicam::MAX_ANGLES, "'{}' would have {} angles: a multicam clip has at most {}", s.name, video.len(), super::multicam::MAX_ANGLES);
        q.sound_angle = audio.iter().position(|t| !t.clips.is_empty()).unwrap_or(0) as u32;
        (q.video, q.audio, q.multicam) = (video, audio, true);
        // (its angles lie side by side: nothing moves with the first of them)
        q.gapless = false;
        for t in q.tracks_mut().filter(|t| t.clips.iter().any(|c| c.connected != Connection::default())) {
            Arc::make_mut(t).clips.iter_mut().for_each(|c| Arc::make_mut(c).connected = Connection::default())
        }
        p.sequences.insert(copy, Arc::new(q));
        Ok(copy)
    })
}
/// A compound clip (with its linked partner) shows a multicam copy of its timeline instead, at its first angle, and sounds as it did: all angles are
/// heard (`AngleSound::Mix`). The timeline that it showed stays. Returns the multicam timeline.
pub fn compound_to_multicam(p: &mut Project, seq: Id, clip: Id) -> Result<Id> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?.clone();
    let c = s.clip(clip).with_context(|| format!("no clip {clip}"))?.clone();
    ensure!(c.kind == ClipKind::Compound, "'{}' is not a compound clip", c.name);
    all_or_nothing(p, |p| {
        let inner = p.seq(c.sequence).map(|q| q.name.clone()).unwrap_or_default();
        let m = multicam_of_timeline(p, c.sequence, &format!("{inner} multicam"))?;
        let ids: Vec<Id> = s.tracks().flat_map(|t| &t.clips).filter(|o| o.id == clip || (c.link != 0 && o.link == c.link && o.kind == ClipKind::Compound && o.sequence == c.sequence)).map(|o| o.id).collect();
        p.seq_mut(m)?.angle_sound = AngleSound::Mix;
        for i in ids {
            super::grade::check_unlocked(p, seq, i)?;
            let sound = s.find(i).is_some_and(|f| f.0.kind == TrackKind::Audio);
            let x = p.clip_mut(seq, i)?;
            (x.kind, x.sequence, x.angle) = (if sound { ClipKind::Compound } else { ClipKind::Multicam }, m, 0);
        }
        Ok(m)
    })
}
