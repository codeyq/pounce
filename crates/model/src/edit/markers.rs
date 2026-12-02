//! Markers of a timeline and ripples (G-97 f). A marker belongs to the picture at its frame and goes where that goes: of several tracks of pictures
//! the lowest one that shows something there. A ripple that this track does not follow leaves it. Where the picture itself was taken out, it lies
//! where that was. Where there is no picture (a gap, behind the end) it keeps its place before the next one, behind the last one; in a timeline of
//! sound alone the sound counts. What moves clips and not time never moves a marker.
use super::transaction::Ed;
use super::whole::on_air;
use crate::model::*;
use pn_base::*;
use crate::ids::HashMap;

/// The tracks that markers go with.
fn tracks(s: &Sequence) -> &Vec<TrackRef> {
    if s.video.iter().any(|t| !t.clips.is_empty()) { &s.video } else { &s.audio }
}
fn shown<'s>(list: &'s [TrackRef]) -> impl Iterator<Item = &'s TrackRef> {
    list.iter().filter(|t| on_air(list, t))
}
impl Ed<'_> {
    /// They stay where they were (`Sequence::markers_stay`).
    pub(crate) fn leave_markers(&mut self) {
        let Some(old) = self.p.sequences.get(&self.s.id) else { return };
        let was: HashMap<Id, Time> = old.markers.iter().map(|m| (m.id, m.t)).collect();
        self.s.markers.iter_mut().for_each(|m| if let Some(t) = was.get(&m.id) { m.t = *t });
    }
    /// Every marker from where it was before the edit; where its picture is gone, as the ripples have moved it (`map_markers`).
    pub(crate) fn follow_pictures(&mut self) {
        let Some(old) = self.p.sequences.get(&self.s.id).cloned() else { return };
        let was: HashMap<Id, Time> = old.markers.iter().map(|m| (m.id, m.t)).collect();
        if was.is_empty() {
            return;
        }
        let now: HashMap<Id, &ClipRef> = self.s.tracks().flat_map(|t| &t.clips).map(|c| (c.id, c)).collect();
        let list = tracks(&old);
        // (an empty timeline has no picture to go by)
        let empty = old.tracks().all(|t| t.clips.is_empty()) && !self.open_tracks().into_iter().any(|tr| self.follows(tr));
        let to: Vec<Option<Time>> = (self.s.markers.iter())
            .map(|m| {
                let t = *was.get(&m.id)?;
                let at = shown(list).find_map(|k| k.at(t).filter(|(_, c)| c.enabled).map(|(_, c)| c));
                match at {
                    Some(c) => frame_now(c, t, &now),
                    None if empty => Some(t),
                    None => Some(beside(list, &now, t, m.t)),
                }
            })
            .collect();
        for (m, t) in self.s.markers.iter_mut().zip(to) {
            if let Some(t) = t {
                m.t = t.max(Time::ZERO)
            }
        }
    }
}
/// Where the picture of a clip that was at `t` is now. None: it was taken out, or lies in the part behind a cut, which goes with everything.
fn frame_now(c: &Clip, t: Time, now: &HashMap<Id, &ClipRef>) -> Option<Time> {
    let x = now.get(&c.id)?;
    // (of a clip that is retimed: its place in the clip)
    let local = c.local_time(t);
    (local >= x.key_origin && local < x.key_origin + x.dur).then(|| x.start + (local - x.key_origin))
}
/// A marker where no picture is: before the next one, behind the last one. `full`: where it would go with everything.
fn beside(list: &[TrackRef], now: &HashMap<Id, &ClipRef>, t: Time, full: Time) -> Time {
    let there = |c: &&ClipRef| c.enabled && now.contains_key(&c.id);
    let next = shown(list).filter_map(|k| k.clips[k.lower_bound(t)..].iter().find(|c| c.start > t && there(c))).min_by_key(|c| c.start);
    let prev = shown(list).filter_map(|k| k.clips[..k.lower_bound(t)].iter().rfind(there)).max_by_key(|c| c.end());
    let end = prev.map(|c| now[&c.id].end());
    let by = match (next, prev) {
        (Some(c), _) => now[&c.id].start - c.start,
        (None, Some(c)) => now[&c.id].end() - c.end(),
        // everything that there was is gone
        (None, None) => return full,
    };
    if by.0 < 0 {
        // no further than to the end of what lies in front of it
        (t + by).max(end.unwrap_or_default()).min(t)
    } else if full > t {
        t + by
    } else {
        t
    }
}
