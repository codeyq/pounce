use super::*;

pub(super) fn tool() -> D {
    D { name: "match_frame", title: "Match frame", zh: "匹配帧", core: false, ro: true, destr: false, idem: true, ops: &["source", "timeline", "elsewhere", "uses"],
        desc: "From the timeline to the source and back, to the frame, through speeds, reverse, freezes, ramps and nested timelines. op=source(at?, clip?, track?) the media and source frame that is shown at a time (default: the playhead; without clip the topmost enabled picture there, else sound): media, source_at (seconds, frame of the media, its timecode), through: nested timelines on the way ; timeline(media, source_at?, timeline?) the reverse: every place where that source frame (default: the mark in, else the first) is on a timeline, all timelines unless one is named; exact=false where a fast clip skips the frame and the nearest is shown ; elsewhere(at?, clip?) the other places that show the same source frame ; uses(media | clip, timeline?) every clip of a media item in every timeline, with its place, source range and whether it is enabled, and in which timelines that timeline is nested. source_at: seconds, frames of the source \"60f\" or its timecode. show=true also shows the result in the app window (source: in the source viewer, timeline and elsewhere: the playhead goes to the first place).",
        schema: || obj(json!({"at": time_s(), "clip": st("Clip id or selector matching one clip."), "track": st("V1, A1..."), "media": st("media id"), "source_at": st("Time of the source: seconds, \"60f\" or its timecode."), "show": boolean("Show it in the app window."), "limit": int("Most places (default 200)."), "timeline": tl_s()})), run }
}
fn rate_of(m: &MediaItem) -> Option<FrameRate> {
    m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0)
}
/// A time of a media item: seconds, frames of the source, or its own timecode.
pub(super) fn source_time(m: &MediaItem, v: &Value) -> Result<Time> {
    let r = rate_of(m).unwrap_or_default();
    let t = parse_dur(v, m.info.tc_rate.filter(|_| v.as_str().is_some_and(|s| s.contains([':', ';']))).unwrap_or(r)).with_context(|| format!("cannot read {v} as a time of the source; use seconds (1.5), frames of the source (\"60f\") or its timecode"))?;
    let start = match (m.info.start_tc, m.info.tc_rate) {
        (Some(f), Some(r)) if v.as_str().is_some_and(|s| s.contains([':', ';'])) => r.from_frame(f),
        _ => Time::ZERO,
    };
    let t = if t >= start { t - start } else { t };
    ensure!(t.0 >= 0 && (m.info.duration.0 <= 0 || t < m.info.duration), "{:.3} s is outside of '{}' (0 to {:.3} s)", t.secs(), m.name, m.info.duration.secs());
    Ok(t)
}
pub(super) fn source_json(m: &MediaItem, t: Time) -> Value {
    let mut o = json!({"s": (t.secs() * 1e6).round() / 1e6});
    if let Some(r) = rate_of(m).filter(|_| !m.info.is_still()) {
        let f = r.to_frame(t);
        o["f"] = json!(f);
        if let (Some(tc), Some(tr)) = (m.info.start_tc, m.info.tc_rate) {
            o["tc"] = json!(tr.timecode(tc + tr.to_frame(r.from_frame(f)), m.info.drop_frame))
        }
    }
    o
}
struct Found {
    media: Id,
    t: Time,
    clip: Id,
    track: Id,
    held: bool,
    through: Vec<Value>,
}
/// What a clip shows at a time of its timeline, down to the media.
fn down(p: &Project, t: &Track, c: &Clip, at: Time, depth: usize) -> Result<Found> {
    let x = p.shown(c, t.kind, at);
    match c.kind {
        ClipKind::Media => Ok(Found { media: c.media, t: x.t, clip: c.id, track: t.id, held: x.held != pn_model::Held::No, through: vec![] }),
        ClipKind::Compound | ClipKind::Multicam => {
            ensure!(depth < MAX_NESTING, "timelines are nested too deep");
            let inner = p.seq(c.sequence).with_context(|| format!("{} has no timeline", cid(c.id)))?;
            let (it, ic) = if c.kind == ClipKind::Multicam {
                let l = inner.list(t.kind);
                let a = l.get(c.angle as usize).context("the angle is gone")?;
                let ic = a.at(x.t).map(|f| f.1).with_context(|| format!("angle {} of '{}' is empty there", c.angle, inner.name))?;
                (a, ic)
            } else {
                top(inner, x.t, t.kind == TrackKind::Audio).with_context(|| format!("'{}' is empty at {}", inner.name, tc(inner, x.t)))?
            };
            let mut f = down(p, it, ic, x.t, depth + 1)?;
            f.through.insert(0, json!({"clip": cid(c.id), "timeline": format!("timeline:{}", inner.id), "name": inner.name, "at": time_json(inner, x.t)}));
            (f.clip, f.track) = (c.id, t.id);
            Ok(f)
        }
        _ => bail!("{} '{}' is no footage: it has no source frame", cid(c.id), c.name),
    }
}
/// What is seen at a time: the topmost enabled picture of footage on a shown track; sound when there is no picture.
fn top(s: &Sequence, at: Time, sound: bool) -> Option<(&TrackRef, &ClipRef)> {
    let footage = |c: &&ClipRef| c.enabled && c.has_source();
    let of = |l: &'_ TrackRef| !l.muted;
    let v = s.video.iter().rev().filter(|t| of(t)).find_map(|t| t.at(at).map(|x| x.1).filter(footage).map(|c| (t, c)));
    let a = || s.audio.iter().filter(|t| of(t)).find_map(|t| t.at(at).map(|x| x.1).filter(footage).map(|c| (t, c)));
    if sound { a() } else { v.or_else(a) }
}
/// Where on the timeline a clip shows a source frame: the first such moment, and whether it is that frame or the nearest one.
fn place(p: &Project, s: &Sequence, t: &Track, c: &Clip, r: FrameRate, want: i64) -> Option<(Time, bool)> {
    let fd = s.rate.frame_dur();
    let n = (c.dur.0 / fd.0.max(1)).max(1);
    let at = |i: i64| c.start + fd * i;
    let frame = |i: i64| {
        let x = p.shown(c, t.kind, at(i));
        (x.held == pn_model::Held::No).then(|| r.to_frame(x.t))
    };
    if c.freeze {
        return (frame(0) == Some(want)).then_some((c.start, true));
    }
    let (lo, hi) = c.source_range();
    let (a, b) = (r.from_frame(want), r.from_frame(want + 1));
    if b <= lo || a >= hi {
        return None;
    }
    let range: Vec<i64> = if c.remap.len() > 1 {
        (0..n).collect()
    } else {
        // the place by the numbers, and what rounding can make of it
        let d = if c.reverse { hi - a } else { a - lo };
        let k = Time((d.0 as f64 / c.speed.abs().max(1e-9)) as i64).0 / fd.0.max(1);
        let reach = 2 + (r.frame_dur().0 as f64 / c.speed.abs().max(1e-9) / fd.0 as f64).ceil().min(1e6) as i64;
        ((k - reach).max(0)..(k + reach + 1).min(n)).collect()
    };
    let hit = range.iter().copied().find(|i| frame(*i) == Some(want));
    if let Some(i) = hit {
        return Some((at(i), true));
    }
    range.iter().filter_map(|i| frame(*i).map(|f| ((f - want).abs(), *i))).min().map(|(_, i)| (at(i), false))
}
fn places(p: &Project, only: Option<Id>, m: &MediaItem, t: Time, not: Option<Id>) -> Vec<(Id, Id, Id, Time, bool, bool)> {
    let r = rate_of(m).unwrap_or(FrameRate::new(m.info.audio.first().map_or(48000, |a| a.sample_rate as i32).max(1), 1));
    let want = r.to_frame(t);
    let mut out = vec![];
    for s in p.sequences.values().filter(|s| only.is_none_or(|o| o == s.id)) {
        // sound that goes with its picture is the same place
        let mut seen: Vec<(Id, Time)> = vec![];
        for k in s.tracks() {
            for c in k.clips.iter().filter(|c| c.kind == ClipKind::Media && c.media == m.id && Some(c.id) != not) {
                if let Some((at, exact)) = place(p, s, k, c, r, want) {
                    if c.link != 0 && seen.contains(&(c.link, at)) {
                        continue;
                    }
                    seen.push((c.link, at));
                    out.push((s.id, k.id, c.id, at, exact, c.enabled && !k.muted));
                }
            }
        }
    }
    out
}
fn list(p: &Project, v: &[(Id, Id, Id, Time, bool, bool)], limit: usize) -> Value {
    let rows: Vec<Value> = v
        .iter()
        .take(limit)
        .filter_map(|(s, k, c, at, exact, on)| {
            let s = p.seq(*s)?;
            let mut o = json!({"timeline": format!("timeline:{}", s.id), "name": s.name, "clip": cid(*c), "track": s.track_label(*k), "at": time_json(s, *at), "exact": exact});
            if !on {
                o["enabled"] = json!(false)
            }
            Some(o)
        })
        .collect();
    json!({"count": v.len(), "places": rows})
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let limit = a.i64("limit").unwrap_or(200) as usize;
    let here = || -> Result<(SequenceRef, Found, Time)> {
        let s = app.seq(a)?;
        let at = a.time("at", app, &s)?;
        let t0 = s.rate.snap_down(at.unwrap_or(app.playhead(&s)));
        let f = match (a.get("clip"), a.track("track", &s)?) {
            (Some(_), _) => {
                let id = a.clip("clip", app, &s)?;
                let (t, _, c) = s.find(id).context("clip")?;
                // a clip without a time: the playhead if it is on it, else its first frame
                let t0 = if at.is_none() && !c.contains(t0) { c.start } else { t0 };
                ensure!(c.contains(t0), "{} is not inside {} ({} to {})", tc(&s, t0), cid(id), tc(&s, c.start), tc(&s, c.end()));
                (down(&p, t, c, t0, 0)?, t0)
            }
            (None, Some(k)) => {
                let t = s.track(k).context("track")?;
                let c = t.at(t0).map(|x| x.1).with_context(|| format!("there is no clip at {} on {}", tc(&s, t0), s.track_label(k)))?;
                (down(&p, t, c, t0, 0)?, t0)
            }
            _ => {
                let (t, c) = top(&s, t0, false).with_context(|| format!("there is no footage at {}", tc(&s, t0)))?;
                (down(&p, t, c, t0, 0)?, t0)
            }
        };
        Ok((s, f.0, f.1))
    };
    let show = |id: Option<Id>, s: Option<Id>, t: Time| -> Result<()> {
        if a.bool("show") != Some(true) {
            return Ok(());
        }
        let u = app.ui.read().clone().context("show=true needs the app window, which is not open")?;
        match (id, s) {
            (Some(m), _) => u.control("select", &json!({"objects": [mid(m)]})).map(|_| ())?,
            (_, Some(s)) => {
                if app.project().active_sequence != s {
                    app.call(&Ctx { actor: "person", ..Ctx::none() }, "timeline", json!({"op": "activate", "timeline": format!("timeline:{s}")}))?;
                }
                app.engine.playback.seek(t, false);
            }
            _ => {}
        }
        if id.is_some() {
            app.engine.source.seek(t, false);
        }
        Ok(())
    };
    Ok(match a.op() {
        "source" => {
            let (s, f, t) = here()?;
            let m = p.media.get(&f.media).with_context(|| format!("{} is not in the project", mid(f.media)))?;
            let mut o = json!({"clip": cid(f.clip), "track": s.track_label(f.track), "at": time_json(&s, t), "media": mid(m.id), "name": m.name, "source_at": source_json(m, f.t)});
            if f.held {
                o["held"] = json!("the clip is longer than its media: the edge frame is held")
            }
            if !f.through.is_empty() {
                o["through"] = json!(f.through)
            }
            show(Some(m.id), None, f.t)?;
            o
        }
        "timeline" => {
            let id = a.id("media")?;
            let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
            let t = match a.get("source_at") {
                Some(v) => source_time(m, v)?,
                None => m.mark_in.unwrap_or_default(),
            };
            let only = a.get("timeline").map(|_| app.seq(a)).transpose()?.map(|s| s.id);
            let v = places(&p, only, m, t, None);
            if let Some(x) = v.first() {
                show(None, Some(x.0), x.3)?;
            }
            with(list(&p, &v, limit), json!({"media": mid(id), "source_at": source_json(m, t)}))
        }
        "elsewhere" => {
            let (s, f, t) = here()?;
            let m = p.media.get(&f.media).context("media")?;
            let mut v = places(&p, None, m, f.t, None);
            v.retain(|x| !(x.0 == s.id && x.3 == t));
            if let Some(x) = v.first() {
                show(None, Some(x.0), x.3)?;
            }
            with(list(&p, &v, limit), json!({"media": mid(m.id), "source_at": source_json(m, f.t)}))
        }
        _ => {
            let id = match a.get("clip") {
                Some(_) => {
                    let s = app.seq(a)?;
                    let c = s.clip(a.clip("clip", app, &s)?).cloned().context("clip")?;
                    ensure!(c.media != 0, "{} is no footage: it has no media", cid(c.id));
                    c.media
                }
                None => a.id("media")?,
            };
            let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
            let only = a.get("timeline").filter(|_| a.get("clip").is_none()).map(|_| app.seq(a)).transpose()?.map(|s| s.id);
            let nested = |s: Id| -> Vec<String> { p.sequences.values().filter(|q| q.tracks().any(|t| t.clips.iter().any(|c| c.is_nested() && c.sequence == s))).map(|q| format!("timeline:{}", q.id)).collect() };
            let mut rows = vec![];
            for s in p.sequences.values().filter(|s| only.is_none_or(|o| o == s.id)) {
                let inside = nested(s.id);
                for t in s.tracks() {
                    for c in t.clips.iter().filter(|c| c.kind == ClipKind::Media && c.media == id) {
                        let (x, y) = c.source_range();
                        let mut o = json!({"timeline": format!("timeline:{}", s.id), "name": s.name, "clip": cid(c.id), "track": s.track_label(t.id), "from": time_json(s, c.start), "to": time_json(s, c.end()), "source_s": [(x.secs() * 1e6).round() / 1e6, (y.secs() * 1e6).round() / 1e6], "enabled": c.enabled && !t.muted});
                        if !inside.is_empty() {
                            o["nested_in"] = json!(inside)
                        }
                        rows.push(o)
                    }
                }
            }
            let n = rows.len();
            rows.truncate(limit);
            json!({"media": mid(id), "name": m.name, "count": n, "uses": rows})
        }
    }
    .into())
}
