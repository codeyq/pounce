//! What the tracks of a project have, kept for as long as they are the same objects: after an edit only those are gone through that it changed.
use crate::{Track, TrackRef};
use std::collections::HashMap;
use std::sync::Arc;

/// (by the addresses of the tracks: no other has one for as long as they are held)
pub struct ByTrack<T>(HashMap<usize, (TrackRef, T)>);
impl<T> Default for ByTrack<T> {
    fn default() -> Self {
        ByTrack(HashMap::new())
    }
}
impl<T: Clone> ByTrack<T> {
    /// What `f` says of each, in their order. What was known of others is let go.
    pub fn of<'a>(&mut self, tracks: impl IntoIterator<Item = &'a TrackRef>, f: impl Fn(&Track) -> T) -> Vec<T> {
        let old = std::mem::take(&mut self.0);
        let mut out = vec![];
        for t in tracks {
            let at = Arc::as_ptr(t) as usize;
            // (one track may stand in two timelines)
            let x = self.0.entry(at).or_insert_with(|| old.get(&at).cloned().unwrap_or_else(|| (t.clone(), f(t))));
            out.push(x.1.clone())
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Clip;
    use std::cell::Cell;
    /// Whatever is edited, the answer is that of the tracks as they are, and only those that changed were asked.
    #[test]
    fn only_what_changed_is_asked() {
        let track = |n: u64, off: Option<u64>| Arc::new(Track { id: n, clips: (0..20).map(|i| Arc::new(Clip { id: n * 100 + i, enabled: off != Some(i), ..Default::default() })).collect(), ..Default::default() });
        let mut tracks: Vec<TrackRef> = vec![track(1, None), track(2, Some(3)), track(3, None)];
        let (asked, mut known) = (Cell::new(0), ByTrack::default());
        let mut ask = |tracks: &[TrackRef]| {
            let before = asked.get();
            let v = known.of(tracks, |t| {
                asked.set(asked.get() + 1);
                t.clips.iter().any(|c| !c.enabled)
            });
            assert_eq!(v, tracks.iter().map(|t| t.clips.iter().any(|c| !c.enabled)).collect::<Vec<_>>());
            asked.get() - before
        };
        assert_eq!((ask(&tracks), ask(&tracks)), (3, 0));
        Arc::make_mut(&mut Arc::make_mut(&mut tracks[0]).clips[7]).enabled = false;
        assert_eq!((ask(&tracks), ask(&tracks)), (1, 0));
        tracks.swap(0, 2);
        assert_eq!(ask(&tracks), 0);
        let out = tracks.remove(1);
        assert_eq!(ask(&tracks), 0);
        tracks.push(out);
        assert_eq!(ask(&tracks), 1);
        tracks.push(tracks[0].clone());
        assert_eq!((ask(&tracks), ask(&tracks)), (0, 0));
    }
}
