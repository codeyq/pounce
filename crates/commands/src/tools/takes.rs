//! Takes (other sources for the place of a clip) and trimming while playing.
use super::*;
use pn_model::edit as ed;
use pn_model::edit::{SourceSpec, TakeLength};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "take", title: "Takes", zh: "备选条次", core: false, ro: false, destr: true, idem: false, ops: &["add", "select", "next", "previous", "rate", "remove", "finalise", "list"],
            desc: "Other sources for the place of a clip; grade, effects and transform stay whichever is shown, linked sound changes along. op=add(clip, media: one or several, in?, out?, sound=true) ; select(clip, take, length=keep|ripple) keep: the place keeps its length, and what was trimmed since is trimmed from the take too; ripple: the clip takes the take's own length and what follows moves ; next/previous(clips, length?) ; rate(clip, take? default the one in use, rating -1..5, note?) ; remove(clip, take) one not in use ; finalise(clips) keeps only the take in use ; list(clip). Takes count from 0.",
            schema: || obj(json!({"clip": st("Clip."), "clips": clips_s(), "media": strs("media ids"), "in": st("Source in."), "out": st("Source out."), "sound": boolean("Linked sound takes the sound of the media (default true)."), "take": int("Take from 0."), "length": en(&["keep", "ripple"], "Length of the place (default keep)."), "rating": int("-1 rejects, 0 to 5."), "note": st("Note."), "ripple_tracks": crate::ripple::arg(), "timeline": tl_s()})), run: take }.into(),
    ]
}
fn length(a: &Args) -> TakeLength {
    if a.str("length") == Some("ripple") { TakeLength::Ripple } else { TakeLength::Keep }
}
fn describe(c: &Clip) -> Value {
    let one = |(i, t): (usize, &Take)| {
        let live = i == c.take as usize;
        let mut o = json!({"take": i, "name": if live { &c.name } else { &t.name }, "media": mid(if live { c.media } else { t.media }), "in_use": live, "rating": t.rating, "seconds": if live { c.dur } else { t.dur }.secs()});
        if !t.note.is_empty() {
            o["note"] = json!(t.note)
        }
        o
    };
    json!({"clip": cid(c.id), "takes": c.takes.iter().enumerate().map(one).collect::<Vec<_>>()})
}
fn take(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let clips: Vec<Id> = if a.get("clips").is_some() { a.need_clips("clips", app, &seq)? } else { vec![a.clip("clip", app, &seq)?] };
    // linked sound goes with its picture
    let mut heads: Vec<Id> = vec![];
    for id in &clips {
        let link = seq.clip(*id).map_or(0, |c| c.link);
        let known = |h: &Id| seq.clip(*h).is_some_and(|c| c.link != 0 && c.link == link);
        let sound = seq.find(*id).is_some_and(|f| f.0.kind == TrackKind::Audio);
        match heads.iter_mut().find(|h| known(h)) {
            Some(h) if seq.find(*h).is_some_and(|f| f.0.kind == TrackKind::Audio) && !sound => *h = *id,
            Some(_) => {}
            None => heads.push(*id),
        }
    }
    let clip = heads[0];
    let have = |id: Id| seq.clip(id).map_or((0, 0), |c| (c.take as usize, c.takes.len()));
    let index = |id: Id| -> Result<usize> {
        match a.get("take") {
            None => Ok(have(id).0),
            Some(_) => a.u32("take").map(|t| t as usize).context("take is a number from 0"),
        }
    };
    let op = a.op();
    if op == "list" {
        let v: Vec<Value> = heads.iter().filter_map(|i| seq.clip(*i)).map(|c| describe(c)).collect();
        return Ok(json!({"clips": v}).into());
    }
    if matches!(op, "add" | "select" | "rate" | "remove") {
        ensure!(heads.len() == 1, "{op} is for one clip, {} were given", heads.len());
    }
    if matches!(op, "select" | "remove") {
        ensure!(a.get("take").is_some(), "take is required (from 0)");
    }
    let label = match op {
        "add" => "Add take",
        "rate" => "Rate take",
        "remove" => "Remove take",
        "finalise" => "Finalise takes",
        _ => "Choose take",
    };
    let p0 = app.project();
    let (r, info) = app.mutate(a, label, |p| {
        match op {
            "add" => {
                let m: Vec<Id> = a.ids("media", "media")?;
                ensure!(!m.is_empty(), "media is required (media:7, ...)");
                for id in m {
                    let item = p0.media_item(id).with_context(|| format!("no media:{id}"))?;
                    let rate = item.info.video.first().map_or(seq.rate, |v| v.rate);
                    let src = SourceSpec { media: id, src_in: a.dur("in", rate)?, src_out: a.dur("out", rate)?, ..Default::default() };
                    ed::add_take(p, sid, clip, &src, a.bool("sound").unwrap_or(true))?;
                }
            }
            "select" => ed::select_take(p, sid, clip, index(clip)?, length(a))?,
            "next" | "previous" => {
                for id in &heads {
                    let (now, n) = have(*id);
                    ensure!(n > 0, "'{}' has no takes", seq.clip(*id).map_or("", |c| c.name.as_str()));
                    ed::select_take(p, sid, *id, if op == "next" { (now + 1) % n } else { (now + n - 1) % n }, length(a))?;
                }
            }
            "rate" => {
                let rating = a.get("rating").map(|_| a.i64("rating").and_then(|r| i8::try_from(r).ok()).context("rating is -1 to 5")).transpose()?;
                ensure!(rating.is_some() || a.get("note").is_some(), "rating or note is required");
                ed::rate_take(p, sid, clip, index(clip)?, rating, a.str("note"))?
            }
            "remove" => ed::remove_take(p, sid, clip, index(clip)?)?,
            _ => {
                for id in &heads {
                    ed::finalise_takes(p, sid, *id)?;
                }
            }
        }
        Ok(p.seq(sid).and_then(|s| s.clip(clip)).map(|c| describe(c)).unwrap_or(Value::Null))
    })?;
    Ok(with(info, r).into())
}
/// The edges of `edits`, else the one of clip (or clips) and edge.
pub(super) fn edges(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<(Id, bool)>> {
    let list: Vec<(Id, bool)> = if a.get("edits").is_some() {
        a.list("edits")
            .iter()
            .map(|v| {
                let id = v.get("clip").and_then(id_of).context("every edit needs 'clip'")?;
                ensure!(seq.clip(id).is_some(), "no clip:{id} in '{}'", seq.name);
                Ok((id, match v["edge"].as_str() {
                    Some("head") => true,
                    Some("tail") => false,
                    _ => bail!("the edit of clip:{id} needs edge: head or tail"),
                }))
            })
            .collect::<Result<_>>()?
    } else {
        vec![(a.clip(if a.get("clip").is_none() && a.get("clips").is_some() { "clips" } else { "clip" }, app, seq)?, a.str("edge") != Some("tail"))]
    };
    ensure!(!list.is_empty(), "no edits given");
    Ok(list)
}
/// Edits that go to one place, each as far as its media and its neighbours let it.
pub(super) fn extend(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    ensure!(a.get("edits").is_some() || a.get("edge").is_some(), "extend needs edge (head or tail) with its clip, or edits");
    let list = edges(app, a, &seq)?;
    let to = a.time("to", app, &seq)?.unwrap_or(app.playhead(&seq));
    let by = match a.str("mode") {
        Some("ripple") => ed::ExtendBy::Ripple,
        Some("resize") => ed::ExtendBy::Resize,
        _ => ed::ExtendBy::Roll,
    };
    let linked = a.bool("linked").unwrap_or(true);
    let safe = a.bool("keep_sync") == Some(true);
    let ((got, kept), info) = app.mutate(a, "Trim: extend", |p| if safe { ed::extend_in_sync(p, sid, &list, to, linked) } else { ed::extend_edits(p, sid, &list, to, by, linked).map(|v| (v, vec![])) })?;
    let f = |t: Time| seq.rate.to_frame_round(t);
    let rows: Vec<Value> = list
        .iter()
        .zip(&got)
        .map(|((id, head), (want, got))| json!({"clip": cid(*id), "edge": if *head { "head" } else { "tail" }, "requested_f": f(*want), "applied_f": f(*got), "clamped": want != got}))
        .collect();
    let mut o = json!({});
    // of one edit at the top, as every other trim says it
    if let [one] = &rows[..] {
        for k in ["requested_f", "applied_f", "clamped"] {
            o[k] = one[k].clone()
        }
    }
    o["edits"] = json!(rows);
    if safe {
        o["kept_in_sync"] = super::edit::kept_in_sync(&seq, &kept)
    }
    let mut o = with(info, o);
    let short = got.iter().filter(|(want, got)| want != got).count();
    if short > 0 {
        let what = if list.len() == 1 { "the edit stopped".to_string() } else { format!("{short} of {} edits stopped", list.len()) };
        warn(&mut o, Some(format!("{what} before {}: the media or a neighbour ends there", tc(&seq, to))))
    }
    Ok(o.into())
}
/// Edges that are trimmed while they play: `delta` (or the way from the first edge to `to`) moves all of them, by what all can give.
pub(super) fn dynamic(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    let list = edges(app, a, &seq)?;
    if let Some(to) = a.time("to", app, &seq)? {
        ensure!(to <= seq.duration(), "{} is beyond the end of '{}' ({}): playing stops there", tc(&seq, to), seq.name, tc(&seq, seq.duration()));
    }
    let at = |id: Id, head: bool| seq.clip(id).map_or(Time::ZERO, |c| if head { c.start } else { c.end() });
    let delta = match (a.time("to", app, &seq)?, a.dur("delta", seq.rate)?, a.f64("rate"), a.f64("seconds")) {
        (Some(to), ..) => to - at(list[0].0, list[0].1),
        (_, Some(d), ..) => d,
        // played at `rate` for so long
        (_, _, Some(r), Some(s)) => Time::from_secs(r * s),
        _ => bail!("give to (where playing stopped), delta, or rate and seconds"),
    };
    let delta = seq.rate.snap(delta);
    let by = match a.str("mode") {
        Some("roll") => ed::TrimBy::Roll,
        Some("resize") => ed::TrimBy::Edge,
        _ => ed::TrimBy::Ripple,
    };
    let linked = a.bool("linked").unwrap_or(true);
    let key = a.str("pass").map(|x| format!("pass:{x}")).unwrap_or_default();
    if a.bool("keep_sync") == Some(true) {
        let [(id, head)] = list[..] else { bail!("takes one edit with keep_sync: clip and edge") };
        let ((d, kept), info) = app.mutate_key(a, "Dynamic trim", &key, |p| ed::trim_in_sync(p, sid, id, head, delta, linked))?;
        let mut o = with(info, json!({"delta": time_json(&seq, d.abs()), "delta_s": d.secs(), "stopped_at": time_json(&seq, at(id, head) + d), "kept_in_sync": super::edit::kept_in_sync(&seq, &kept)}));
        if d != delta {
            warn(&mut o, Some(format!("asked for {:.3} s, {:.3} s were possible", delta.secs(), d.secs())));
        }
        return Ok(o.into());
    }
    let (r, info) = app.mutate_key(a, "Dynamic trim", &key, |p| ed::trim_set(p, sid, &list, by, delta, linked))?;
    let d = r.by;
    let mut o = with(info, json!({"delta": time_json(&seq, d.abs()), "delta_s": d.secs(), "stopped_at": time_json(&seq, at(list[0].0, list[0].1) + d)}));
    if d != delta {
        let why = r.stop.map_or(String::new(), |x| format!(": {}", stopped(&seq, x)));
        warn(&mut o, Some(format!("asked for {:.3} s, {:.3} s were possible{why}", delta.secs(), d.secs())));
    }
    Ok(o.into())
}
/// Edges of `edits` by one amount, `delta` or from the first of them to `to`.
pub(super) fn set(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let op = a.op();
    let list = edges(app, a, &seq)?;
    let at = |(id, head): (Id, bool)| seq.clip(id).map_or(Time::ZERO, |c| if head { c.start } else { c.end() });
    let delta = match (a.dur("delta", seq.rate)?, a.time("to", app, &seq)?) {
        (Some(d), _) => d,
        (None, Some(t)) => t - at(list[0]),
        _ => bail!("{op} needs delta or to"),
    };
    let by = match op {
        "roll" => ed::TrimBy::Roll,
        "ripple" => ed::TrimBy::Ripple,
        _ if a.bool("overwrite") == Some(true) => ed::TrimBy::Over,
        _ => ed::TrimBy::Edge,
    };
    let key = super::edit::merge_key(a, &format!("trim:{op}:{list:?}"));
    if op == "ripple" && a.bool("keep_sync") == Some(true) {
        let [(id, head)] = list[..] else { bail!("takes one edit with keep_sync: clip and edge") };
        let ((d, kept), info) = app.mutate_key(a, "Trim: ripple", &key, |p| ed::trim_in_sync(p, seq.id, id, head, delta, a.bool("linked").unwrap_or(true)))?;
        let f = |t: Time| seq.rate.to_frame_round(t);
        return Ok(with(info, json!({"requested_f": f(delta), "applied_f": f(d), "clamped": f(delta) != f(d), "kept_in_sync": super::edit::kept_in_sync(&seq, &kept)})).into());
    }
    let (r, info) = app.mutate_key(a, &format!("Trim: {op}"), &key, |p| ed::trim_set(p, seq.id, &list, by, delta, a.bool("linked").unwrap_or(true)))?;
    let f = |t: Time| seq.rate.to_frame_round(t);
    let row = |(id, head): &(Id, bool)| {
        let back = r.edges.iter().any(|x| (x.0, x.1) == (*id, *head) && x.2);
        let k = if back { -1 } else { 1 };
        json!({"clip": cid(*id), "edge": if *head { "head" } else { "tail" }, "requested_f": f(delta) * k, "applied_f": f(r.by) * k, "clamped": f(delta) != f(r.by)})
    };
    let mut o = json!({"requested_f": f(delta), "applied_f": f(r.by), "clamped": f(delta) != f(r.by), "edits": list.iter().map(row).collect::<Vec<_>>()});
    if let Some(x) = r.stop.filter(|_| f(delta) != f(r.by)) {
        o["stopped_by"] = json!(stopped(&seq, x))
    }
    Ok(with(info, o).into())
}
/// What kept a set of edges from going further.
pub(super) fn stopped(seq: &Sequence, x: ed::Stop) -> String {
    let on = |c: Id| seq.find(c).map_or(String::new(), |f| format!(" on {}", seq.track_label(f.0.id)));
    match x {
        ed::Stop::Media(c, head) => format!("the media of clip:{c}{} {} there", on(c), if head { "begins" } else { "ends" }),
        ed::Stop::Short(c) => format!("clip:{c}{} keeps at least one frame", on(c)),
        ed::Stop::Beside(o, c) => format!("clip:{o}{} is beside clip:{c} (op=ripple moves it, op=roll moves the cut, overwrite=true covers it)", on(o)),
        ed::Stop::Start(c) => format!("clip:{c}{}: the timeline starts there", on(c)),
    }
}
