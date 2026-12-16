//! The everyday edits as commands of their own: gaps, edit points, lengths, replacing, matching frames, timelines from bins, flags, crops,
//! fades, moves over a picture, playback, stills. None of them is listed to clients by default (`core` false).
use super::*;

mod build;
mod crop;
mod fades;
mod flags;
mod gap;
mod length;
mod matching;
mod nudge;
mod pan;
pub use pan::parts as pan_parts;
mod playback;
mod replace;
mod stills;
mod table;
pub(crate) mod versus;
pub(crate) mod retime;

pub(super) fn tools() -> Vec<ToolDef> {
    [gap::tool, nudge::tool, length::tool, replace::tool, matching::tool, build::tool, versus::tool, flags::tool, crop::tool, fades::tool, pan::tool, playback::tool, stills::tool, table::tool].iter().map(|f| f().into()).collect()
}
pub(crate) use crop::{fitted, ratio, source};
pub(crate) use flags::matches as flagged;
/// (can be rehearsed, can be taken back with a batch); None = as other edits.
pub(super) fn outside(tool: &str, op: &str) -> Option<(bool, bool)> {
    match (tool, op) {
        ("still_export", "plan") => Some((true, true)),
        ("still_export", _) => Some((false, false)),
        ("playback", "state" | "get") => Some((true, true)),
        // kept for this Mac
        ("playback", "set") => Some((false, false)),
        ("playback", _) => Some((false, true)),
        _ => None,
    }
}
/// A length that may be finer than a frame: "0.25f", "3ms", "480smp" (samples of the timeline), and everything `parse_dur` takes.
pub(crate) fn fine(v: &Value, seq: &Sequence) -> Option<Time> {
    if let Some(s) = v.as_str().map(str::trim) {
        let num = |x: &str| x.trim().parse::<f64>().ok().filter(|x| x.is_finite() && x.abs() < 1e9);
        if let Some(n) = s.strip_suffix("smp").and_then(num) {
            return Some(Time((n * FLICKS as f64 / seq.sample_rate.max(1) as f64).round() as i64));
        }
        if let Some(n) = s.strip_suffix('f').and_then(num).filter(|n| n.fract() != 0.0) {
            return Some(Time((n * seq.rate.frame_dur().0 as f64).round() as i64));
        }
    }
    parse_dur(v, seq.rate)
}
/// "12f" for whole frames, else milliseconds.
pub(crate) fn amount(seq: &Sequence, t: Time) -> Value {
    let f = seq.rate.to_frame_round(t);
    if seq.rate.from_frame(f) == t { json!(format!("{f:+}f")) } else { json!(format!("{:+.3}ms", t.secs() * 1e3)) }
}
/// What was asked for and what was done, when they differ.
pub(crate) fn applied(seq: &Sequence, o: &mut Value, want: Time, got: Time, why: &str) {
    o["applied"] = amount(seq, got);
    if want != got {
        o["requested"] = amount(seq, want);
        o["clamped"] = json!(true);
        o["stopped_by"] = json!(why)
    }
}
/// Runs an edit of one timeline; linked sound that is out of sync after it and was not before is named in the result (`sync_changed`).
pub(crate) fn edited<R>(app: &App, a: &Args, seq: &Sequence, label: &str, key: &str, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<(R, Value)> {
    let ((r, sync), mut info) = app.mutate_key(a, label, key, |p| {
        let r = f(p)?;
        Ok((r, sync_change(seq, p.seq(seq.id).map(|s| &**s))))
    })?;
    if !sync.is_empty() {
        info["sync_changed"] = json!(sync)
    }
    Ok((r, info))
}
/// Linked sound that is not in sync with its picture after an edit, and was before.
pub(crate) fn sync_change(before: &Sequence, after: Option<&Sequence>) -> Vec<Value> {
    let Some(after) = after else { return vec![] };
    let old = pn_model::edit::out_of_sync(before);
    pn_model::edit::out_of_sync(after)
        .into_iter()
        .filter(|x| !old.contains(x))
        .map(|(v, a, d)| json!({"picture": cid(v), "sound": cid(a), "sound_late_ms": (d.secs() * 1e6).round() / 1e3}))
        .collect()
}
