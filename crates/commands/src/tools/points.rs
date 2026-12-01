//! Marks between which a source is placed (three- and four-point editing).
use super::*;
use pn_model::edit::{FourPoint, Range};

pub(super) const FOUR: &[&str] = &["ask", "fit", "ignore_source_in", "ignore_source_out", "ignore_range_in", "ignore_range_out"];
pub(super) fn range_s() -> Value {
    json!({"type": "object", "description": "Marks of the timeline: {in?, out?, sound_in?, sound_out?}.", "additionalProperties": true})
}
pub(super) fn four(a: &Args) -> FourPoint {
    match a.str("four_point") {
        Some("fit") => FourPoint::Fit,
        Some("ignore_source_in") => FourPoint::IgnoreSourceIn,
        Some("ignore_source_out") => FourPoint::IgnoreSourceOut,
        Some("ignore_range_in") => FourPoint::IgnoreRangeIn,
        Some("ignore_range_out") => FourPoint::IgnoreRangeOut,
        _ => FourPoint::Ask,
    }
}
/// The range an edit is asked to go into; None when nothing was said of one.
pub(super) fn range(app: &App, a: &Args, seq: &Sequence) -> Result<Option<(Range, FourPoint)>> {
    let Some(v) = a.get("range").filter(|v| !v.is_null()) else {
        ensure!(a.get("four_point").is_none(), "four_point goes with range");
        return Ok(None);
    };
    let r = Args::new(v.clone()).context("range is an object: {in, out, sound_in, sound_out}")?;
    for k in r.map().keys() {
        ensure!(["in", "out", "sound_in", "sound_out"].contains(&k.as_str()), "unknown mark '{k}' of range; valid: in, out, sound_in, sound_out")
    }
    let t = |k: &str| r.time(k, app, seq);
    Ok(Some((Range { start: t("in")?, end: t("out")?, sound_start: t("sound_in")?, sound_end: t("sound_out")? }, four(a))))
}
