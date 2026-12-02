//! What lies in a range of a timeline, as it goes to the clipboard.
use super::clipboard::{Payload, copied};
use super::locked::open_places;
use super::transaction::{Tr, tx};
use crate::model::*;
use pn_base::*;
use serde_json::Value;

/// What lies in [a, b) on the given tracks (empty = all unlocked) as copied clips, parts where the range cuts them, with the empty time before
/// the first and the length of the range: pasted at `a` (by overwrite after a lift, by insert after an extract) it lies as before. None: nothing
/// but empty time.
pub fn copy_range(p: &Project, seq: Id, a: Time, b: Time, tracks: &[Id]) -> Result<Option<Value>> {
    let mut part = p.clone();
    // (what is copied stays where it is)
    open_places(&mut part, seq);
    let mut inside = vec![];
    let (a, b) = tx(&mut part, seq, |e| {
        let (a, b) = (e.snap(a), e.snap(b));
        ensure!(a.0 >= 0 && b > a, "the range must start at 0 or later and be at least one frame long");
        e.links = false;
        let of: Vec<Tr> = e.tracks_or_all(tracks)?;
        for tr in &of {
            e.split_track(*tr, a);
            e.split_track(*tr, b);
        }
        for tr in &of {
            inside.extend(e.t(*tr).clips.iter().filter(|c| c.start >= a && c.end() <= b).map(|c| c.id));
        }
        Ok((a, b))
    })?;
    if inside.is_empty() {
        return Ok(None);
    }
    let first = part.seq(seq).and_then(|s| inside.iter().filter_map(|c| s.clip(*c)).map(|c| c.start).min()).unwrap_or(a);
    let mut load = Payload::parse(&copied(&part, seq, &inside, true)?)?;
    (load.lead, load.span) = (first - a, b - a);
    Ok(Some(serde_json::to_value(load)?))
}
