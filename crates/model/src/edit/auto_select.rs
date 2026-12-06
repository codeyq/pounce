//! Auto-select: the tracks that paste, marks and navigation look at.
use super::clipboard::Payload;
use crate::model::*;
use pn_base::*;
use serde_json::{Value, json};
use std::collections::HashMap;

/// Tracks with auto-select. When none has it, all of them: somebody who switched all of them off still goes from cut to cut.
pub fn selected_tracks(s: &Sequence) -> Vec<&TrackRef> {
    let any = s.tracks().any(|t| t.auto_select);
    s.tracks().filter(|t| !any || t.auto_select).collect()
}
/// Where copied clips land while nobody names a track: on the tracks they come from as far as those have auto-select, else on the next one above
/// that has it, else on the first. Tracks keep their order; a track that does not exist yet is made as before.
pub fn onto_selected_tracks(p: &Project, seq: Id, payload: &Value) -> Result<Value> {
    let load = Payload::parse(payload, p)?;
    let s = p.seq(seq).with_context(|| format!("no timeline with id {seq}"))?;
    let mut to: HashMap<(&str, usize), usize> = HashMap::new();
    for (kind, word) in [(TrackKind::Video, "video"), (TrackKind::Audio, "audio"), (TrackKind::Subtitle, "subtitle")] {
        let list = s.list(kind);
        let mut from: Vec<usize> = load.clips.iter().filter(|i| i.track == kind).map(|i| i.index).collect();
        from.sort_unstable();
        from.dedup();
        if from.is_empty() || list.is_empty() {
            continue;
        }
        ensure!(list.iter().any(|t| t.auto_select), "no {word} track has auto-select: switch one on, or name the track");
        let mut least = 0;
        for i in from {
            let at = i.max(least);
            let free = |j: &usize| list.get(*j).is_none_or(|t| t.auto_select);
            // the first copied track finds its place anywhere; those behind it stay above, on tracks of their own
            let j = (at..=list.len().max(at)).find(free).filter(|j| *j < list.len() || i >= list.len() || least > 0);
            let j = match j {
                Some(j) => j,
                None => (least..list.len()).find(free).unwrap_or(list.len().max(least)),
            };
            to.insert((word, i), j);
            least = j + 1;
        }
    }
    let mut out = payload.clone();
    for x in out["clips"].as_array_mut().into_iter().flatten() {
        let (k, i) = (x["track"].as_str().unwrap_or("").to_string(), x["index"].as_u64().unwrap_or(0) as usize);
        if let Some(j) = to.iter().find(|((w, n), _)| *w == k && *n == i).map(|x| *x.1) {
            x["index"] = json!(j);
        }
    }
    Ok(out)
}
