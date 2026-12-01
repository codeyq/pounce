//! Gaps as objects: the empty time in front of a clip. They are found, trimmed, taken out and put somewhere else; what lies behind the last
//! clip of a track is no gap.
use super::transaction::{Ed, Tr, all_or_nothing, tx};
use super::{PlaceMode, Placed, SourceSpec, place};
use crate::model::*;
use pn_base::*;

/// Empty time [from, to) in front of a clip.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Gap {
    pub track: Id,
    pub from: Time,
    pub to: Time,
}
impl Gap {
    pub fn dur(&self) -> Time {
        self.to - self.from
    }
}
/// Whole frames: sound may begin and end between them, less than one is no gap.
fn of_track(t: &Track, r: FrameRate) -> impl Iterator<Item = Gap> + '_ {
    let ends = std::iter::once(Time::ZERO).chain(t.clips.iter().map(|c| c.end()));
    ends.zip(t.clips.iter().map(|c| c.start)).map(move |(a, b)| whole(r, a, b)).filter(|(a, b)| a < b).map(|(from, to)| Gap { track: t.id, from, to })
}
fn whole(r: FrameRate, a: Time, b: Time) -> (Time, Time) {
    (-r.snap_down(-a), r.snap_down(b))
}
/// Gaps of the tracks (none named = all), by track and time.
pub fn gaps_of(s: &Sequence, tracks: &[Id]) -> Vec<Gap> {
    s.tracks().filter(|t| tracks.is_empty() || tracks.contains(&t.id)).flat_map(|t| of_track(t, s.rate)).collect()
}
/// The gap of a track that contains t.
pub fn gap_at(s: &Sequence, track: Id, t: Time) -> Option<Gap> {
    let k = s.track(track)?;
    // in front of the first clip that begins behind t, or nowhere
    let i = k.clips.partition_point(|c| c.start <= t);
    let (a, b) = (if i == 0 { Time::ZERO } else { k.clips[i - 1].end() }, k.clips.get(i)?.start);
    let (from, to) = whole(s.rate, a, b);
    (from <= t && t < to).then_some(Gap { track, from, to })
}
impl Ed<'_> {
    fn gap(&self, track: Id, t: Time) -> Result<(Tr, Gap)> {
        let tr = self.track(track)?;
        self.unlocked(tr)?;
        let g = of_track(self.t(tr), self.s.rate).find(|g| g.from <= t && t < g.to);
        Ok((tr, g.with_context(|| format!("there is no gap before a clip at {} on {}", self.tc(t), self.label(tr)))?))
    }
    /// The gap gets longer by d (shorter: d < 0, at most by all of it); what follows it moves.
    fn stretch(&mut self, tr: Tr, g: Gap, d: Time) -> Result<Time> {
        let d = self.snap(d).max(-g.dur());
        if d.0 > 0 {
            self.open_time(g.to, d, &[(tr, g.to)])?;
        } else if d.0 < 0 {
            self.close_time(g.to + d, g.to, &[tr])?;
        }
        Ok(d)
    }
}
/// Moves one edge of the gap at t by delta (> 0 = later). With ripple the gap gets longer or shorter and everything behind it moves; the gap
/// begins where it began. Without, the clip on that side is trimmed (`trim`). Returns the delta applied: limited by the length of the gap, or
/// by the media and neighbours of the clip that is trimmed.
pub fn trim_gap(p: &mut Project, seq: Id, track: Id, t: Time, head: bool, delta: Time, ripple: bool, linked: bool) -> Result<Time> {
    if ripple {
        return tx(p, seq, |e| {
            e.links = linked;
            let (tr, g) = e.gap(track, t)?;
            let d = e.stretch(tr, g, if head { -delta } else { delta })?;
            Ok(if head { -d } else { d })
        });
    }
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?;
    let tr = s.track(track).with_context(|| format!("no track with id {track}"))?;
    let g = gap_at(s, track, t).with_context(|| format!("there is no gap before a clip at {} on {}", t.clock(), s.track_label(track)))?;
    // sound may end a little before the frame
    let clip = if head { tr.clips.iter().rev().find(|c| c.end() <= g.from) } else { tr.clips.iter().find(|c| c.start >= g.to) };
    let id = clip.with_context(|| format!("the gap on {} begins where the timeline begins: there is no clip to trim", s.track_label(track)))?.id;
    super::trim(p, seq, id, !head, delta, false, linked)
}
/// Gives the gap at t a length, 0 closes it; what follows moves.
pub fn set_gap(p: &mut Project, seq: Id, track: Id, t: Time, dur: Time) -> Result<Time> {
    tx(p, seq, |e| {
        ensure!(dur.0 >= 0, "a gap cannot be shorter than 0");
        let (tr, g) = e.gap(track, t)?;
        let dur = e.snap(dur);
        e.stretch(tr, g, dur - g.dur())
    })
}
/// Closes these gaps, named by their track and a time in them, in one ripple: those that lie at the same time on several tracks close
/// together, and one that had closed with another counts as closed. Returns how many are gone.
pub fn close_gaps(p: &mut Project, seq: Id, at: &[(Id, Time)]) -> Result<usize> {
    tx(p, seq, |e| {
        let mut found: Vec<(Tr, Gap)> = at.iter().map(|(k, t)| e.gap(*k, *t)).collect::<Result<_>>()?;
        found.sort_by_key(|(tr, g)| (std::cmp::Reverse(g.from), std::cmp::Reverse(g.to), tr.0 as u8, tr.1));
        found.dedup();
        let n = found.len();
        let mut k = 0;
        while k < n {
            let (a, b) = (found[k].1.from, found[k].1.to);
            let same = found[k..].iter().take_while(|x| (x.1.from, x.1.to) == (a, b)).count();
            // later gaps went first: what is left of this one begins where it began
            let own: Vec<Tr> = found[k..k + same].iter().filter(|(tr, g)| e.gap(g.track, a).is_ok_and(|x| x.0 == *tr && x.1 == *g)).map(|x| x.0).collect();
            if !own.is_empty() {
                e.close_time(a, b, &own)?;
            } else {
                // another ripple took a part of it along: the rest
                for (tr, g) in &found[k..k + same] {
                    if let Ok((_, rest)) = e.gap(g.track, a) && rest.from == a && rest.to < b {
                        e.close_time(rest.from, rest.to, &[*tr])?;
                    }
                }
            }
            k += same;
        }
        Ok(n)
    })
}
/// Opens an empty range at t: on these tracks, where a clip that spans t is divided, and on those that follow ripples. No tracks: as
/// `insert_gap`, nothing is divided.
pub fn paste_gap(p: &mut Project, seq: Id, t: Time, dur: Time, tracks: &[Id]) -> Result<()> {
    tx(p, seq, |e| {
        let (t, d) = (e.snap(t), e.snap(dur));
        ensure!(t.0 >= 0 && d.0 > 0, "a gap needs a start of at least 0 and at least one frame");
        let mut own = vec![];
        for id in tracks {
            let tr = e.track(*id)?;
            e.unlocked(tr)?;
            own.push(tr);
        }
        let own = e.insert_points(&own, t);
        e.open_time(t, d, &own)
    })
}
/// Puts a source exactly into a gap: the picture on a video track, the sound on an audio track, both (linked) where a gap of each has the same
/// times. `speed`: its whole range at the speed that fits, else as much of it as the gap is long. Nothing else changes.
pub fn fill_gap(p: &mut Project, seq: Id, gaps: &[Gap], src: &SourceSpec, speed: bool) -> Result<Placed> {
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?;
    let (first, label) = (gaps.first().context("no gap given")?, |g: &Gap| s.track_label(g.track));
    let on = |k: TrackKind| gaps.iter().filter(|g| s.track(g.track).is_some_and(|t| t.kind == k)).map(|g| g.track).collect::<Vec<_>>();
    let (v, a) = (on(TrackKind::Video), on(TrackKind::Audio));
    ensure!(v.len() + a.len() == gaps.len(), "subtitles are added, not placed: subtitle(op=add)");
    ensure!(v.len() <= 1 && a.len() <= 1, "fill takes one gap, or one on a video and one on an audio track with the same times");
    ensure!(
        gaps.iter().all(|g| (g.from, g.to) == (first.from, first.to)),
        "the gaps on {} do not have the same times: fill them one by one",
        gaps.iter().map(label).collect::<Vec<_>>().join(" and ")
    );
    for g in gaps {
        let found = gap_at(s, g.track, g.from);
        ensure!(found == Some(*g), "there is no such gap on {} any more", label(g));
    }
    let src = SourceSpec { want_video: src.want_video && !v.is_empty(), want_audio: src.want_audio && !a.is_empty(), ..src.clone() };
    let mode = if speed { PlaceMode::FitToFill } else { PlaceMode::Overwrite };
    let all: Vec<Id> = v.iter().chain(&a).copied().collect();
    let (from, dur, free) = (first.from, first.dur(), move |s: &Sequence| s.tracks().filter(|t| !all.contains(&t.id)).map(|t| t.clips.clone()).collect::<Vec<_>>());
    let before = free(s);
    all_or_nothing(p, |p| {
        let r = place(p, seq, &src, mode, from, v.first().copied(), a.first().copied(), Some(dur))?;
        // several streams of sound need tracks of their own
        ensure!(p.seq(seq).is_some_and(|s| free(s) == before), "the source has more sound than the gap has tracks: give one stream, or use place");
        ensure!((r.start, r.end) == (from, from + dur), "the source fills {} of the {} of the gap: use how=speed, or place", (r.end - r.start).clock(), dur.clock());
        Ok(r)
    })
}
