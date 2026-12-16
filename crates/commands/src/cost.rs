//! What a change costs, told by its rehearsal (mcp-dry-run): which clips it touches, how many frames of which timelines are another picture afterwards and
//! have to be drawn again, and how long the work itself took on the draft.
use crate::together::{Place, touched};
use crate::*;
use std::collections::BTreeMap;
use std::time::Instant;

/// Clips that are named; of more the number is told.
const NAMED: usize = 48;
/// `affected` and `cost` of a rehearsal.
pub(crate) fn tell(info: &mut Value, before: &Project, after: &Project, since: Instant) {
    let t = touched(before, after);
    info["affected"] = json!(t.at.keys().take(NAMED).map(|c| format!("clip:{c}")).collect::<Vec<_>>());
    if t.at.len() > NAMED {
        info["affected_count"] = json!(t.at.len())
    }
    let mut by: BTreeMap<Id, Vec<(i64, i64)>> = BTreeMap::new();
    t.at.values().flatten().for_each(|(q, _, a, b)| by.entry(*q).or_default().push((*a, *b)));
    for p in &t.places {
        // a track, or the settings of a timeline: all of it
        let whole = match p {
            Place::Header(q) | Place::Timeline(q) => Some(*q),
            Place::Track(k) => after.sequences.having_id(*k).chain(before.sequences.having_id(*k)).find(|q| q.track(*k).is_some()).map(|q| q.id),
            _ => None,
        };
        if let Some(q) = whole.and_then(|q| after.seq(q)) {
            by.entry(q.id).or_default().push((0, q.frame_count()))
        }
    }
    let mut frames = 0;
    let timelines: serde_json::Map<String, Value> = by
        .into_iter()
        .filter_map(|(q, mut l)| {
            l.sort_unstable();
            let (mut n, mut end) = (0, i64::MIN);
            for (a, b) in l {
                n += (b - a.max(end)).max(0);
                end = end.max(b)
            }
            frames += n;
            let rate = after.seq(q).or(before.seq(q))?.rate;
            Some((format!("timeline:{q}"), json!({"frames": n, "seconds": (rate.from_frame(n).secs() * 1e3).round() / 1e3})))
        })
        .filter(|x| x.1["frames"] != 0)
        .collect();
    let ms = since.elapsed().as_secs_f64() * 1e3;
    info["cost"] = json!({"ms": (ms * 1e2).round() / 1e2, "clips": t.at.len(), "frames_drawn_again": frames, "timelines": timelines});
}
