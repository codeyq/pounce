//! Markers of timelines and of clips. A clip's marker stays on its content: its time counts as keyframes of the clip do (`Clip::key_origin`). Here and
//! for whoever calls, times are always those of the timeline.
use super::transaction::{Ed, MAX_TIMELINE, Tr, in_place};
use crate::model::*;
use pn_base::*;

/// A marker and where it is: `clip` is the clip that it belongs to, None for one of the timeline itself.
#[derive(Clone, Debug)]
pub struct MarkerAt<'a> {
    pub marker: &'a Marker,
    pub clip: Option<&'a ClipRef>,
    pub track: Option<&'a TrackRef>,
    pub t: Time,
}
impl MarkerAt<'_> {
    /// It lies in what its clip shows (a trim can leave it outside, where it waits).
    pub fn seen(&self) -> bool {
        self.clip.is_none_or(|c| self.t >= c.start && self.t < c.end())
    }
}
/// All markers of a timeline and of its clips, in their order in time.
pub fn markers(s: &Sequence) -> Vec<MarkerAt<'_>> {
    let mut all: Vec<MarkerAt> = s.markers.iter().map(|m| MarkerAt { marker: m, clip: None, track: None, t: m.t }).collect();
    for k in s.tracks() {
        // (nearly no clip has any)
        for c in k.clips.iter().filter(|c| !c.markers.is_empty()) {
            all.extend(c.markers.iter().map(|m| MarkerAt { marker: m, clip: Some(c), track: Some(k), t: at(c, m) }))
        }
    }
    all.sort_by_key(|m| (m.t, m.marker.id));
    all
}
/// Where a marker of a clip is on the timeline.
pub fn at(c: &Clip, m: &Marker) -> Time {
    c.start + (m.t - c.key_origin)
}
/// A marker of the timeline or of one of its clips.
pub fn marker(s: &Sequence, id: Id) -> Option<MarkerAt<'_>> {
    if let Some(m) = s.markers.iter().find(|m| m.id == id) {
        return Some(MarkerAt { marker: m, clip: None, track: None, t: m.t });
    }
    s.tracks().find_map(|k| k.clips.iter().find_map(|c| c.markers.iter().find(|m| m.id == id).map(|m| MarkerAt { marker: m, clip: Some(c), track: Some(k), t: at(c, m) })))
}
/// Keywords as they are kept: without spaces around them, no empty one, each once.
pub fn keywords_of<'a>(list: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    list.into_iter().map(str::trim).filter(|k| !k.is_empty() && seen.insert(k.to_lowercase())).map(String::from).collect()
}
fn on_grid(e: &Ed, mut m: Marker) -> Result<Marker> {
    ensure!(m.t.0 >= 0 && m.dur.0 >= 0 && m.t + m.dur <= MAX_TIMELINE, "a marker must lie between 0 and {}", MAX_TIMELINE.clock());
    (m.t, m.dur) = (e.snap(m.t), e.snap(m.dur));
    if let Some(c) = &mut m.chapter {
        ensure!(c.thumb.abs() <= MAX_TIMELINE, "the picture of a chapter must lie between 0 and {}", MAX_TIMELINE.clock());
        c.thumb = e.snap((m.t + c.thumb).max(Time::ZERO)) - m.t;
    }
    Ok(m)
}
fn identify(e: &mut Ed, m: &mut Marker) -> Result<Id> {
    ensure!(m.id == 0 || marker(&e.s, m.id).is_none(), "marker {} exists already", m.id);
    if m.id == 0 || m.id >= e.p.next_id {
        m.id = e.p.new_id();
    }
    Ok(m.id)
}
/// Returns the marker's id (a new one unless given).
pub fn add_marker(p: &mut Project, seq: Id, m: Marker) -> Result<Id> {
    in_place(p, seq, |e| {
        let mut m = on_grid(e, m)?;
        let id = identify(e, &mut m)?;
        e.s.markers.push(m);
        Ok(id)
    })
}
/// A marker on a clip; `m.t` is a time of the timeline inside of it.
pub fn add_clip_marker(p: &mut Project, seq: Id, clip: Id, m: Marker) -> Result<Id> {
    in_place(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        let mut m = inside(e, tr, i, on_grid(e, m)?)?;
        let id = identify(e, &mut m)?;
        let c = e.cm(tr, i);
        c.markers.push(m);
        c.markers.sort_by_key(|m| (m.t, m.id));
        Ok(id)
    })
}
/// A marker of a clip, with the time that the clip keeps.
fn inside(e: &Ed, tr: Tr, i: usize, m: Marker) -> Result<Marker> {
    let c = e.c(tr, i);
    ensure!(m.chapter.is_none(), "a chapter begins at a marker of the timeline, not at one of a clip: add one with marker(op=add, at, role=chapter)");
    ensure!(m.t >= c.start && m.t < c.end(), "a marker of '{}' lies in it: from {} to {}", c.name, e.tc(c.start), e.tc(c.end()));
    Ok(Marker { t: m.t - c.start + c.key_origin, ..m })
}
/// The marker with that id becomes this one; `m.t` is a time of the timeline. One of a clip stays with its clip.
pub fn update_marker(p: &mut Project, seq: Id, m: Marker) -> Result<()> {
    in_place(p, seq, |e| {
        let m = on_marker(e, m)?;
        match place_of(e, m.id)? {
            None => {
                let m = on_grid(e, m)?;
                if let Some(old) = e.s.markers.iter_mut().find(|x| x.id == m.id) {
                    *old = m;
                }
            }
            Some((tr, i)) => {
                e.unlocked(tr)?;
                let was = e.c(tr, i).markers.iter().find(|x| x.id == m.id).map(|x| at(e.c(tr, i), x));
                // one that a trim left outside keeps its place while something else of it changes
                let m = if was == Some(m.t) && m.chapter.is_none() {
                    let c = e.c(tr, i);
                    Marker { t: m.t - c.start + c.key_origin, dur: e.snap(m.dur), ..m }
                } else {
                    inside(e, tr, i, on_grid(e, m)?)?
                };
                let c = e.cm(tr, i);
                if let Some(old) = c.markers.iter_mut().find(|x| x.id == m.id) {
                    *old = m;
                }
                c.markers.sort_by_key(|m| (m.t, m.id));
            }
        }
        Ok(())
    })
}
fn on_marker(e: &Ed, m: Marker) -> Result<Marker> {
    ensure!(m.dur.0 >= 0 && m.t.abs() <= MAX_TIMELINE && m.dur <= MAX_TIMELINE, "a marker must lie between 0 and {}", MAX_TIMELINE.clock());
    ensure!(marker(&e.s, m.id).is_some(), "no marker with id {}", m.id);
    Ok(m)
}
/// The clip that a marker belongs to; None: the timeline.
fn place_of(e: &Ed, id: Id) -> Result<Option<(Tr, usize)>> {
    if e.s.markers.iter().any(|m| m.id == id) {
        return Ok(None);
    }
    let found = e.all().into_iter().find_map(|tr| e.t(tr).clips.iter().position(|c| c.markers.iter().any(|m| m.id == id)).map(|i| (tr, i)));
    found.map(Some).with_context(|| format!("no marker with id {id}"))
}
pub fn remove_marker(p: &mut Project, seq: Id, marker: Id) -> Result<()> {
    in_place(p, seq, |e| {
        match place_of(e, marker)? {
            None => e.s.markers.retain(|m| m.id != marker),
            Some((tr, i)) => {
                e.unlocked(tr)?;
                e.cm(tr, i).markers.retain(|m| m.id != marker);
            }
        }
        Ok(())
    })
}
/// The next (or previous) marker that is not hidden and passes: those of the timeline, and those of clips on tracks with auto-select, where they are
/// seen.
pub fn next_marker<'a>(s: &'a Sequence, t: Time, forward: bool, pass: impl Fn(&MarkerAt) -> bool) -> Option<MarkerAt<'a>> {
    let all = markers(s).into_iter().filter(|m| !m.marker.off && m.seen() && m.track.is_none_or(|k| k.auto_select) && pass(m));
    if forward { all.filter(|m| m.t > t).min_by_key(|m| m.t) } else { all.filter(|m| m.t < t).max_by_key(|m| m.t) }
}
