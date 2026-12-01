//! Where the tracks of a source land.
use super::*;
use pn_model::edit as ed;

/// "V1", "A2": a track of a source.
pub(super) fn name(kind: TrackKind, n: u32) -> String {
    format!("{}{n}", if kind == TrackKind::Audio { "A" } else { "V" })
}
/// The n of "A2", for a track of this kind.
fn number(kind: TrackKind, s: &str) -> Result<u32> {
    let s = s.trim();
    if s == "none" {
        return Ok(0);
    }
    let up = s.to_uppercase();
    let want = if kind == TrackKind::Audio { 'A' } else { 'V' };
    let n = up.strip_prefix(want).and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=64).contains(n));
    n.with_context(|| format!("'{s}' is no {} track of a source: {want}1, {want}2 … or none", if want == 'A' { "sound" } else { "picture" }))
}
pub(super) fn set(p: &mut Project, sid: Id, track: Id, source: &str) -> Result<()> {
    let kind = p.seq(sid).and_then(|s| s.track(track).map(|t| t.kind)).context("no such track")?;
    ensure!(kind != TrackKind::Subtitle, "a subtitle track is no destination of a source");
    ed::set_destination(p, sid, track, number(kind, source)?)
}
/// What lands where: {"V1": "V2", "A1": "A2"}.
pub(super) fn list(s: &Sequence) -> Value {
    let v: serde_json::Map<String, Value> = s.tracks().filter(|t| t.source != 0).map(|t| (name(t.kind, t.source), json!(s.track_label(t.id)))).collect();
    Value::Object(v)
}
