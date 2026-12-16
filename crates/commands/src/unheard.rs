//! An edit made sound silent by its speed: said where it is set (G5 of V-6, round 16), not again when the clip is cut, moved or copied.
use crate::*;
use std::collections::HashSet;

/// What decides whether a clip is heard: what it plays, how fast, and with which pitch.
fn of(c: &Clip) -> (Id, Id, u64, bool, String, String) {
    (c.media, c.sequence, c.speed.to_bits(), c.preserve_pitch, format!("{:?}", c.remap), format!("{:?}", c.audio.find("pitch")))
}
/// Only these are looked at: others are within what can be followed at any pitch.
fn far(c: &Clip) -> bool {
    !c.freeze && (c.remap.len() > 1 || c.speed.abs() > 4.0 || c.speed.abs() < 0.06)
}
/// Samples that were made anew are of a recording: a clip that plays another one from now on has none of them (one sentence per clip, at most eight).
fn resting(before: &Project, after: &Project) -> Vec<String> {
    use pn_model::samples::{EDITS, KIND, Recording, recording};
    let idle = |p: &Project, c: &Clip, e: &Effect| e.enabled && e.kind == KIND && recording(e.params.text(EDITS)).is_some_and(|r| Recording::of(p, c).is_none_or(|n| !n.is(&r)));
    let mut out = vec![];
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let was = before.seq(*id);
        if was.is_some_and(|w| Arc::ptr_eq(w, s)) {
            continue;
        }
        let changed = s.audio.iter().filter(|t| !was.and_then(|w| w.track(t.id)).is_some_and(|w| Arc::ptr_eq(w, t)));
        for c in changed.flat_map(|t| &t.clips).filter(|c| pn_model::samples::has(&c.afx)) {
            let old = was.and_then(|w| w.clip(c.id));
            if old.is_some_and(|o| Arc::ptr_eq(o, c)) {
                continue;
            }
            let known = |e: &Effect| old.is_some_and(|o| o.afx.iter().any(|x| x.id == e.id && idle(before, o, x)));
            if out.len() < 8 && c.afx.iter().any(|e| idle(after, c, e) && !known(e)) {
                out.push(format!("'{}' (clip:{}) plays another recording than the one whose samples were repaired: they are left as they are in it", c.name, c.id))
            }
        }
    }
    out
}
pub(crate) fn told(before: &Project, after: &Project) -> Vec<String> {
    let mut v = resting(before, after);
    v.append(&mut silent(before, after));
    v
}
/// One sentence per clip (at most eight, then their number).
fn silent(before: &Project, after: &Project) -> Vec<String> {
    let mut out = vec![];
    if pn_model::actor() == "person" {
        return out;
    }
    let mut known = None;
    let mut more = 0;
    for (id, s) in after.sequences.changed_pairs(&before.sequences) {
        let was = before.seq(*id);
        if was.is_some_and(|w| Arc::ptr_eq(w, s)) {
            continue;
        }
        for t in &s.audio {
            if was.and_then(|w| w.track(t.id)).is_some_and(|w| Arc::ptr_eq(w, t)) {
                continue;
            }
            for c in t.clips.iter().filter(|c| c.enabled && far(c)) {
                // what it was already; of a new one (a copy, a part), what any was
                let same = match was.and_then(|w| w.clip(c.id)) {
                    Some(o) => Arc::ptr_eq(o, c) || far(o) && o.enabled && of(o) == of(c),
                    None => known.get_or_insert_with(|| before.sequences.values().flat_map(|s| &s.audio).flat_map(|t| &t.clips).filter(|c| far(c)).map(|c| of(c)).collect::<HashSet<_>>()).contains(&of(c)),
                };
                if same {
                    continue;
                }
                match pn_engine::unheard::of_clip(after, s, c) {
                    Some(_) if out.len() >= 8 => more += 1,
                    Some(w) => out.push(w),
                    None => {}
                }
            }
        }
    }
    if more > 0 {
        out.push(format!("the sound of {more} more clips is not heard by their speed"))
    }
    out
}
