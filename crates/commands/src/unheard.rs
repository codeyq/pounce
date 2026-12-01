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
/// One sentence per clip (at most eight, then their number).
pub(crate) fn told(before: &Project, after: &Project) -> Vec<String> {
    let mut out = vec![];
    if pn_model::actor() == "person" {
        return out;
    }
    let mut known = None;
    let mut more = 0;
    for (id, s) in &after.sequences {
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
