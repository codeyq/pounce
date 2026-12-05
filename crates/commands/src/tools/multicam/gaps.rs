//! Multicam clips apart at the gaps of their recordings, and timelines or compound clips made into multicam ones (multi-split-gaps).
use super::*;

/// op=split_gaps: one multicam timeline for every stretch of recordings that a gap of `gap` seconds (default 1) or more keeps apart.
pub(super) fn split(app: &App, a: &Args) -> Result<Out> {
    let (s, _) = target(app, a)?;
    let secs = a.f64("gap").unwrap_or(1.0);
    ensure!(secs.is_finite() && (1.0 / 1000.0..=86400.0).contains(&secs), "gap: {secs} s is out of range: 0.001 to 86400 seconds");
    let gap = Time::from_secs(secs);
    let (parts, info) = app.mutate(a, "Split multicam at gaps", |p| ed::split_at_gaps(p, s.id, gap))?;
    let p = app.project();
    let rows: Vec<Value> = parts
        .iter()
        .map(|(id, from, to, kept)| {
            let q = p.seq(*id);
            let left: Vec<String> = (0..ed::angles(&s)).filter(|i| !kept.contains(i)).map(|i| ed::angle_name(&s, i).to_string()).collect();
            json!({"timeline": tl(*id), "name": q.map_or("", |q| q.name.as_str()), "from_s": from.secs(), "to_s": to.secs(), "start_timecode": q.map(|q| tc(q, Time::ZERO)), "angles": kept.iter().map(|i| ed::angle_name(&s, *i)).collect::<Vec<_>>(), "without": left})
        })
        .collect();
    Ok(with(info, json!({"timelines": rows, "kept": tl(s.id), "gap_s": secs})).into())
}
/// op=from_timeline: a timeline (or the timeline of a compound clip, which then shows it) as a multicam timeline.
pub(super) fn from_timeline(app: &App, a: &Args) -> Result<Out> {
    if a.get("clip").is_some() {
        let seq = app.seq(a)?;
        let id = a.clip("clip", app, &seq)?;
        let inner = seq.clip(id).and_then(|c| app.project().seq(c.sequence).cloned());
        let (m, info) = app.mutate(a, "Compound clip to multicam", |p| ed::compound_to_multicam(p, seq.id, id))?;
        let p = app.project();
        let mut o = with(info, json!({"timeline": tl(m), "clip": cid(id), "angles": p.seq(m).map_or(json!([]), |q| describe(&p, q)["angles"].clone())}));
        // one angle is seen: what lay over it (titles, cutaways, what was above it in a composite) is named
        let layers: Vec<&TrackRef> = inner.iter().flat_map(|q| &q.video).filter(|t| !t.clips.is_empty()).collect();
        let over: Vec<String> = layers.iter().enumerate().skip(1).filter(|(_, t)| !t.muted && t.clips.iter().any(|c| c.enabled)).map(|(k, t)| format!("{} (angle {k})", inner.as_ref().map_or(String::new(), |q| q.track_label(t.id)))).collect();
        if !over.is_empty() {
            warn(&mut o, Some(format!("a multicam clip shows one angle: what lay over the picture went out of sight: {}. multicam(op=switch, clip, at, angle) shows it; a title belongs on a track above the clip", over.join(", "))))
        }
        return Ok(o.into());
    }
    let s = app.seq(a)?;
    let name = a.str("name").unwrap_or("").to_string();
    let (m, info) = app.mutate(a, "Timeline to multicam", |p| ed::multicam_of_timeline(p, s.id, &name))?;
    let p = app.project();
    Ok(with(info, json!({"timeline": tl(m), "from": tl(s.id), "angles": p.seq(m).map_or(json!([]), |q| describe(&p, q)["angles"].clone())})).into())
}
