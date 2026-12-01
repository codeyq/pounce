//! Markers of the timeline and of its clips, for whoever shows or changes one: the time is always that of the timeline.
use pn_base::*;
use pn_model::{Marker, Sequence, edit as ed};

pub fn find(q: &Sequence, id: Id) -> Option<Marker> {
    ed::marker(q, id).map(|m| Marker { t: m.t, ..m.marker.clone() })
}
/// The clip that it belongs to.
pub fn owner(q: &Sequence, id: Id) -> Option<Id> {
    ed::marker(q, id).and_then(|m| m.clip.map(|c| c.id))
}
/// All that are seen, in their order in time.
pub fn all(q: &Sequence) -> Vec<Marker> {
    ed::markers(q).into_iter().filter(|m| m.seen()).map(|m| Marker { t: m.t, ..m.marker.clone() }).collect()
}
/// Moments that navigation goes to: not the hidden ones, nor those of clips on tracks without auto-select.
pub fn moments(q: &Sequence) -> Vec<Time> {
    ed::markers(q).into_iter().filter(|m| !m.marker.off && m.seen() && m.track.is_none_or(|k| k.auto_select)).map(|m| m.t).collect()
}
