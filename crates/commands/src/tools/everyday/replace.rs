use super::*;
use pn_model::edit as ed;

pub(super) fn tool() -> D {
    D { name: "replace", title: "Replace clips", zh: "替换片段", core: false, ro: false, destr: true, idem: false, ops: &["clip", "media"],
        desc: "Another source in the slot of a clip: its place, length, link, transitions and fades stay. op=clip(clip, source, align, at?, source_at?, keep?) source as in place: \"media:7\" or {media, in, out, speed}. align=head (default): the source range begins at the head of the slot; tail: it ends there; playhead: the source frame source_at (default: the playhead of the source viewer) lies at timeline time at (default: the playhead), as a match on action needs it; fit: the whole source range at the speed that fills the slot. keep: what of the old clip stays: grade, fx, transform, audio (default all four), speed; [] keeps nothing. A source that does not cover the slot is refused with how much it covers. media(media, with, keep?, timeline?) every use of one media item is replaced by another, with the same source times; uses that the other does not cover are refused and named.",
        schema: || obj(json!({"clip": st("Clip id or selector matching one clip."), "source": json!({"description": "\"media:7\" or an object.", "anyOf": [{"type": "string"}, {"type": "object", "additionalProperties": true}]}), "align": en(&["head", "tail", "playhead", "fit"], "Which source frames."), "at": time_s(), "source_at": st("Time of the source: seconds, frames of the source \"60f\" or its timecode."), "keep": json!({"type": "array", "items": {"type": "string", "enum": KEEP}, "description": "What stays of the old clip (default grade, fx, transform, audio)."}), "media": st("media id"), "with": st("media id"), "timeline": tl_s()})), run }
}
const KEEP: &[&str] = &["grade", "fx", "transform", "audio", "speed"];
fn keep(a: &Args) -> ed::ReplaceKeep {
    if a.get("keep").is_none() {
        return Default::default();
    }
    let w = a.strings("keep");
    let has = |k: &str| w.iter().any(|x| x == k);
    ed::ReplaceKeep { grade: has("grade"), fx: has("fx"), transform: has("transform"), audio: has("audio"), speed: has("speed") }
}
fn placed(seq: &Sequence, r: &ed::Placed) -> Value {
    json!({"video": r.video.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "audio": r.audio.iter().map(|i| cid(*i)).collect::<Vec<_>>(), "start": time_json(seq, r.start), "end": time_json(seq, r.end)})
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    if a.op() == "media" {
        return media(app, a);
    }
    let id = a.clip("clip", app, &seq)?;
    let src = a.get("source").context("'source' is required: \"media:7\" or {\"media\": \"media:7\", \"in\": \"2s\"}")?;
    let spec = super::super::edit::spec(app, src, &seq)?;
    let p = app.project();
    let align = match a.str("align").unwrap_or("head") {
        "tail" => ed::ReplaceAlign::Tail,
        "fit" => ed::ReplaceAlign::Fit,
        "playhead" => {
            let m = p.media.get(&spec.media).context("align=playhead needs a media source")?;
            let rate = m.info.video.first().map(|v| v.rate).unwrap_or(seq.rate);
            let source = match a.get("source_at") {
                Some(v) => super::matching::source_time(m, v)?,
                None => {
                    let s = &app.engine.source;
                    let shown = s.program().and_then(|x| x.project.seq(x.seq).and_then(|q| q.video.iter().chain(&q.audio).flat_map(|t| &t.clips).next().map(|c| c.media)));
                    ensure!(shown == Some(m.id), "the source viewer does not show {}: give source_at (a time of it)", mid(m.id));
                    s.position()
                }
            };
            let at = a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq));
            ed::ReplaceAlign::Sync { at, source: rate.snap_down(source) }
        }
        _ => ed::ReplaceAlign::Head,
    };
    let k = keep(a);
    let (r, info) = edited(app, a, &seq, "Replace", "", |p| {
        let spec = super::super::graphics::filled(p, &spec)?;
        ed::replace_clip(p, seq.id, id, &spec, align, k)
    })?;
    Ok(with(info, placed(&seq, &r)).into())
}
/// Every use of an item, with the same source times.
fn media(app: &App, a: &Args) -> Result<Out> {
    let (from, to) = (a.id("media")?, a.id("with")?);
    let p = app.project();
    let new = p.media.get(&to).with_context(|| format!("no media:{to}"))?.clone();
    let old = p.media.get(&from).with_context(|| format!("no media:{from}"))?.clone();
    ensure!(from != to, "media and with are the same item");
    let only = a.get("timeline").map(|_| app.seq(a)).transpose()?.map(|s| s.id);
    let mut uses: Vec<(Id, ClipRef, TrackKind, bool)> = vec![];
    // (of timelines that are not read, those whose clips use it at a glance)
    for s in p.sequences.using(|g| only.is_none_or(|o| o == g.id), |m| m == from).filter(|s| only.is_none_or(|o| o == s.id)) {
        for t in s.tracks() {
            uses.extend(t.clips.iter().filter(|c| c.kind == ClipKind::Media && c.media == from).map(|c| (s.id, c.clone(), t.kind, t.locked)))
        }
    }
    ensure!(!uses.is_empty(), "{} '{}' is not used{}", mid(from), old.name, if only.is_some() { " in this timeline" } else { "" });
    let locked: Vec<String> = uses.iter().filter(|u| u.3).map(|u| cid(u.1.id)).collect();
    ensure!(locked.is_empty(), "{} lie on locked tracks: unlock them first", locked.join(", "));
    let k = keep(a);
    let ends = |kind: TrackKind| if kind == TrackKind::Audio { new.info.audio.first().map(|x| x.duration) } else { new.info.video.first().map(|x| x.duration) };
    let short: Vec<String> = uses
        .iter()
        .filter(|(_, c, kind, _)| !new.info.is_still() && ends(*kind).is_none_or(|e| c.source_range().1 > e + Time(64)))
        .map(|(_, c, kind, _)| match ends(*kind) {
            Some(e) => format!("{} uses {:.3} s to {:.3} s, the other has {:.3} s", cid(c.id), c.source_range().0.secs(), c.source_range().1.secs(), e.secs()),
            None => format!("{} is {}, the other has none", cid(c.id), if *kind == TrackKind::Audio { "sound" } else { "picture" }),
        })
        .collect();
    ensure!(short.is_empty(), "'{}' does not cover what is used of '{}': {}", new.name, old.name, short.join("; "));
    let (n, info) = app.mutate(a, "Replace media", |p| {
        for (s, c, ..) in &uses {
            let x = p.clip_mut(*s, c.id)?;
            x.media = to;
            x.stream = 0;
            x.stabilization = None;
            super::super::conform::read_on(x, &old, &new);
            if x.name == old.name {
                x.name = new.name.clone()
            }
            if !k.grade {
                (x.grade, x.group) = (None, 0);
                x.versions.clear()
            }
            if !k.fx {
                x.fx.clear()
            }
            if !k.transform {
                x.video = Default::default()
            }
            if !k.audio {
                x.audio = Default::default();
                x.afx.clear()
            }
        }
        let on: std::collections::BTreeSet<Id> = uses.iter().map(|u| u.0).collect();
        on.into_iter().for_each(|s| pn_model::edit::settle_sequence(p, s));
        Ok(uses.len())
    })?;
    Ok(with(info, json!({"replaced": n, "clips": uses.iter().map(|u| cid(u.1.id)).collect::<Vec<_>>()})).into())
}
