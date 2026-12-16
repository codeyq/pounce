//! Replays of a game or a show that several cameras record (fast-replay): while the files are still being written, or after, moments are marked on the clock of the cameras, and
//! the marks become slow-motion clips of every angle, one after the other, with a stinger over each cut. Nothing here goes on air: what comes of it is a timeline.
use super::*;
use pn_model::edit as ed;

/// What a mark for a replay has among its keywords.
pub const KEYWORD: &str = "replay";
/// Seconds of the action before and after a mark.
const BEFORE: f64 = 4.0;
const AFTER: f64 = 2.0;
/// What clips of a stinger are called.
const STINGER: &str = "Stinger";
/// Shorter than this is no replay, frames of the recording.
const LEAST: i64 = 5;

/// A recording of an angle: where it begins on the clock of the cameras.
struct Take {
    clip: ClipRef,
    at: Time,
}
/// What an angle has recorded. How long it is the medium says: one that is still being written is longer by now than what was put into the multicam timeline.
fn takes(s: &Sequence, angle: usize) -> Vec<Take> {
    let t = s.video.get(angle).into_iter().flat_map(|t| &t.clips);
    t.filter(|c| c.kind == ClipKind::Media && c.enabled && c.speed > 0.0).map(|c| Take { at: c.start - c.src_in, clip: c.clone() }).collect()
}
fn recorded(p: &Project, c: &Clip) -> Time {
    p.media.get(&c.media).map_or(Time::ZERO, |m| m.info.video.get(c.stream as usize).filter(|v| v.frames > 0).map_or(m.info.duration, |v| v.rate.from_frame(v.frames)))
}
/// Up to where the cameras have come, on their clock.
fn edge(p: &Project, s: &Sequence) -> Time {
    (0..s.video.len()).flat_map(|i| takes(s, i)).map(|t| t.at + recorded(p, &t.clip)).max().unwrap_or_default()
}
/// The cameras of a call: `multicam`, a multicam `clip`, else the multicam timeline that is open, or the only one that there is.
fn cameras(app: &App, a: &Args) -> Result<SequenceRef> {
    if a.get("multicam").is_some() || a.get("clip").is_some() {
        return super::multicam::target(app, a).map(|x| x.0);
    }
    let p = app.project();
    if let Some(s) = p.active().filter(|s| s.multicam) {
        return Ok(s.clone());
    }
    // (which ones are multicam is seen at a glance: only the one that is meant is read)
    let all: Vec<pn_model::timelines::Glance> = p.sequences.glances().filter(|g| g.multicam).collect();
    match &all[..] {
        [g] => p.seq(g.id).cloned().with_context(|| format!("no timeline:{}", g.id)),
        [] => bail!("there is no multicam timeline: the recordings of the cameras become one with multicam(op=create, media, method=timecode); mark files that are still being written as such first (media_set values={{\"growing\": true}})"),
        _ => bail!("multicam: which one? {}", all.iter().map(|s| format!("timeline:{} '{}'", s.id, s.name)).collect::<Vec<_>>().join(", ")),
    }
}
/// `capture op=mark`: a moment for a replay, on the clock of the cameras; without a time where they have come to.
pub(super) fn mark(app: &App, a: &Args) -> Result<Out> {
    let s = cameras(app, a)?;
    let p = app.project();
    let end = edge(&p, &s);
    ensure!(end.0 > 0, "'{}' has no pictures yet", s.name);
    let back = a.f64("back").unwrap_or(0.0);
    ensure!((0.0..=600.0).contains(&back), "back: 0 to 600 s");
    let t = match a.time("at", app, &s)? {
        Some(t) => t,
        None => (end - Time::from_secs(back) - s.rate.frame_dur()).max(Time::ZERO),
    };
    let t = s.rate.snap_down(t);
    ensure!(t.0 >= 0 && t < end, "{} is after what the cameras have recorded (up to {})", tc(&s, t), tc(&s, end));
    let n = s.markers.iter().filter(|m| m.keywords.iter().any(|k| k == KEYWORD)).count() + 1;
    let name = a.str("name").map(str::trim).filter(|n| !n.is_empty()).map_or_else(|| format!("Replay {n}"), str::to_string);
    let (id, info) = app.mutate(a, "Mark for replay", |p| {
        let id = p.new_id();
        let q = p.seq_mut(s.id)?;
        q.markers.push(Marker { id, t, name: name.clone(), color: LabelColor::Orange, keywords: vec![KEYWORD.into()], ..Default::default() });
        q.markers.sort_by_key(|m| m.t);
        Ok(id)
    })?;
    Ok(with(info, json!({"marker": id, "name": name, "at": time_json(&s, t), "multicam": format!("timeline:{}", s.id), "recorded_to": time_json(&s, end), "note": "capture(op=replay) makes slow-motion clips of what is marked"})).into())
}
/// One clip of a replay: of which angle, what of its recording.
struct Part {
    angle: usize,
    clip: ClipRef,
    from: Time,
    to: Time,
    /// Seconds that are not recorded (yet).
    short: f64,
}
/// What an angle has of a moment; None: nothing of it, or too little.
fn part(p: &Project, s: &Sequence, angle: usize, t: Time, (before, after): (Time, Time)) -> Option<Part> {
    takes(s, angle)
        .into_iter()
        .filter_map(|x| {
            let m = p.media.get(&x.clip.media)?;
            let v = m.info.video.get(x.clip.stream as usize)?;
            let end = recorded(p, &x.clip);
            let here = t - x.at;
            // (the moment itself has to be in it)
            if m.offline || here.0 < 0 || here >= end {
                return None;
            }
            let (from, to) = (v.rate.snap((here - before).max(Time::ZERO)), v.rate.snap((here + after).min(end)));
            let short = (before + after - (to - from)).secs().max(0.0);
            (v.rate.to_frame_round(to - from) >= LEAST).then_some(Part { angle, clip: x.clip, from, to, short })
        })
        .max_by(|a, b| (a.to - a.from).cmp(&(b.to - b.from)))
}
/// The moments: markers by number or name, times; else every marker that was made for it, else all of them.
fn moments(app: &App, a: &Args, s: &Sequence) -> Result<Vec<(Time, String)>> {
    let of = |m: &Marker| (m.t, if m.name.trim().is_empty() { format!("Replay at {}", tc(s, m.t)) } else { m.name.trim().to_string() });
    let named = a.list("marks");
    if named.is_empty() {
        let own: Vec<&Marker> = s.markers.iter().filter(|m| !m.off && m.keywords.iter().any(|k| k == KEYWORD)).collect();
        let v: Vec<_> = if own.is_empty() { s.markers.iter().filter(|m| !m.off).map(of).collect() } else { own.into_iter().map(of).collect() };
        ensure!(!v.is_empty(), "nothing is marked on '{}': capture(op=mark) marks where the cameras have come to, marker(op=add, timeline=timeline:{}, at) any moment; or marks=[times]", s.name, s.id);
        return Ok(v);
    }
    named
        .iter()
        .map(|v| {
            let id = v.as_str().and_then(|x| x.strip_prefix("marker:")).and_then(|x| x.parse::<Id>().ok());
            if let Some(m) = s.markers.iter().find(|m| Some(m.id) == id || v.as_str() == Some(m.name.as_str())) {
                return Ok(of(m));
            }
            ensure!(id.is_none(), "{v} is no marker of '{}'", s.name);
            let t = crate::args::parse_time(v, app, s).with_context(|| format!("marks: {v} is neither a marker of '{}' nor a time", s.name))?;
            Ok((s.rate.snap_down(t), format!("Replay at {}", tc(s, t))))
        })
        .collect()
}
/// `capture op=replay`.
pub(super) fn build(app: &App, a: &Args) -> Result<Out> {
    let s = cameras(app, a)?;
    let p = app.project();
    let marks = moments(app, a, &s)?;
    ensure!(marks.len() <= 200, "{} moments; at most 200 at once", marks.len());
    let angles: Vec<usize> = match &a.list("angles")[..] {
        [] => (0..s.video.len()).collect(),
        l => l.iter().map(|v| super::multicam::angle_of(v, &s)).collect::<Result<_>>()?,
    };
    let (before, after) = (a.f64("before").unwrap_or(BEFORE), a.f64("after").unwrap_or(AFTER));
    ensure!((0.0..=60.0).contains(&before) && (0.0..=60.0).contains(&after) && before + after > 0.0, "before, after: 0 to 60 s");
    let speed = a.f64("speed").unwrap_or(50.0);
    ensure!((5.0..=100.0).contains(&speed), "speed: 5 to 100 %, not {speed}");
    let around = (Time::from_secs(before), Time::from_secs(after));
    // what is laid over each cut: a movie (its picture is seen through where it is transparent), or a transition
    let stinger = a.opt_id("stinger")?;
    let over = match stinger {
        Some(id) => {
            let m = p.media.get(&id).with_context(|| format!("stinger: there is no media:{id}"))?;
            ensure!(m.info.has_video() && !m.info.is_still() && !m.offline, "stinger: '{}' is no movie that is here", m.name);
            ensure!((0.1..=10.0).contains(&m.info.duration.secs()), "stinger: '{}' is {:.1} s long; 0.1 to 10 s", m.name, m.info.duration.secs());
            if !m.info.video.first().is_some_and(|v| v.alpha) {
                value::warn(format!("the stinger '{}' has no transparency: it covers the picture as long as it is seen", m.name))
            }
            Some((id, m.info.duration, m.info.has_audio()))
        }
        None => None,
    };
    let kind = a.str("transition").unwrap_or("push");
    ensure!(over.is_some() || kind == "none" || schemas::TRANSITIONS.iter().any(|t| t.id == kind && t.category != "audio"), "transition: '{kind}' is none; schema_get(kind=transition) lists them, or none");
    let mut missed = vec![];
    let mut plan: Vec<(Time, &str, Vec<Part>)> = vec![];
    for (t, name) in &marks {
        let v: Vec<Part> = angles.iter().filter_map(|i| part(&p, &s, *i, *t, around)).collect();
        if v.is_empty() { missed.push(json!({"mark": name, "at": time_json(&s, *t), "why": "no angle has recorded it"})) } else { plan.push((*t, name, v)) }
    }
    ensure!(!plan.is_empty(), "none of the {} moments is recorded: '{}' has pictures up to {}", marks.len(), s.name, tc(&s, edge(&p, &s)));
    let name = a.str("name").map(str::trim).filter(|n| !n.is_empty()).unwrap_or("Replays");
    let (o, info) = app.mutate(a, "Build replays", |p| {
        let there = p.sequences.glances().find(|x| x.name == name && !x.multicam).map(|x| x.id);
        let q = match there {
            Some(x) => x,
            None => ed::new_sequence(p, name, s.rate, s.width, s.height, 2, 1)?,
        };
        while p.seq(q).context("timeline")?.video.len() < 2 {
            ed::add_track(p, q, TrackKind::Video, None, "")?;
        }
        if p.seq(q).context("timeline")?.audio.is_empty() {
            ed::add_track(p, q, TrackKind::Audio, None, "")?;
        }
        let (rate, v1, v2, a1) = {
            let x = p.seq(q).context("timeline")?;
            ensure!(!x.video[0].locked && !x.video[1].locked, "the tracks of '{name}' are locked");
            (x.rate, x.video[0].id, x.video[1].id, x.audio[0].id)
        };
        // behind the replays that are there (the stinger at their end reaches further: the next one begins under it), and behind whatever else lies on the tracks that are written to
        let mut cursor = {
            let x = p.seq(q).context("timeline")?;
            let others = x.video[1].clips.iter().chain(&x.audio[0].clips).filter(|c| !(c.kind == ClipKind::Media && c.name == STINGER));
            rate.snap(x.video[0].clips.iter().chain(others).map(|c| c.end()).max().unwrap_or_default())
        };
        let first = cursor;
        let (mut out, mut cuts) = (vec![], vec![]);
        for (t, mark, parts) in &plan {
            let at = cursor;
            let mut clips = vec![];
            for x in parts {
                let camera = ed::angle_name(&s, x.angle);
                let camera = if camera.is_empty() { format!("{}", x.angle + 1) } else { camera.to_string() };
                let src = ed::SourceSpec { media: x.clip.media, src_in: Some(x.from), src_out: Some(x.to), want_audio: false, video_stream: x.clip.stream, speed: speed / 100.0, name: Some(format!("{mark} · {camera}")), ..Default::default() };
                let placed = ed::place(p, q, &src, ed::PlaceMode::Overwrite, cursor, Some(v1), None, None)?;
                let id = *placed.video.first().context("nothing was placed")?;
                let shot = p.media.get(&x.clip.media).and_then(|m| m.info.video.get(x.clip.stream as usize)).map_or(0.0, |v| v.rate.fps());
                // (as the angle looks, with whoever made it look so; what is in its grade has numbers of its own in each copy)
                let mut look = (*x.clip).clone();
                ed::fresh_ids(p, &mut look);
                let c = p.clip_mut(q, id)?;
                (c.grade, c.versions, c.fx, c.input, c.video, c.group, c.by_ai) = (look.grade, look.versions, look.fx, look.input, look.video, look.group, look.by_ai);
                // (more pictures than were recorded are asked for: those between are made)
                if shot * speed / 100.0 < rate.fps() - 0.01 {
                    c.retime = RetimeMode::OpticalFlow
                }
                cuts.push((cursor, id));
                cursor = rate.snap(p.seq(q).and_then(|x| x.clip(id)).map_or(placed.end, |c| c.end()));
                let mut o = json!({"clip": cid(id), "angle": camera});
                if x.short > 0.05 {
                    o["not_recorded_s"] = json!((x.short * 100.0).round() / 100.0)
                }
                clips.push(o)
            }
            out.push(json!({"mark": mark, "of": time_json(&s, *t), "at": time_json(p.seq(q).context("timeline")?, at), "clips": clips}))
        }
        let mut stingers = 0;
        match over {
            Some((media, long, sound)) => {
                // its middle lies over the cut; also at the beginning and at the end, half of it
                let half = Time(long.0 / 2);
                for t in cuts.iter().map(|c| c.0).chain([cursor]) {
                    let (start, from) = if t >= half { (t - half, Time::ZERO) } else { (Time::ZERO, half - t) };
                    let src = ed::SourceSpec { media, src_in: Some(from), src_out: Some(long), want_audio: sound, name: Some(STINGER.into()), ..Default::default() };
                    ed::place(p, q, &src, ed::PlaceMode::Overwrite, rate.snap(start), Some(v2), Some(a1), None)?;
                    stingers += 1
                }
            }
            None if kind != "none" => {
                let dur = rate.from_frame((rate.fps() * 0.4).round().max(2.0) as i64);
                for (_, id) in cuts.iter().filter(|c| c.0 > Time::ZERO) {
                    ed::set_transition(p, q, *id, true, Some(Transition { kind: kind.into(), dur, ..Default::default() }))?;
                    stingers += 1
                }
            }
            None => {}
        }
        Ok(json!({"timeline": format!("timeline:{q}"), "name": name, "replays": out, "over_cuts": stingers, "seconds": (cursor - first).secs()}))
    })?;
    let mut o = with(info, o);
    if !missed.is_empty() {
        o["missed"] = json!(missed)
    }
    if o["replays"].to_string().contains("not_recorded_s") {
        o["note"] = json!("where the cameras had not recorded all of a moment the clip is as long as what there is; made again later it is whole")
    }
    Ok(o.into())
}
