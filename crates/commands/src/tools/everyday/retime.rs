//! `speed`: what a person says (percent, frames per second, a length) becomes the factor; filling a place; ramps by presets and segments.
use super::*;
use pn_model::edit as ed;

/// Ready-made ramps: speeds of segments of the source, (part of the source, speed).
pub const PRESETS: &[(&str, &[(f64, f64)])] = &[
    ("slow_in", &[(0.35, 0.4), (0.65, 1.0)]),
    ("slow_out", &[(0.65, 1.0), (0.35, 0.4)]),
    ("speed_up", &[(0.5, 1.0), (0.5, 2.0)]),
    ("flash_in", &[(0.4, 4.0), (0.6, 1.0)]),
    ("flash_out", &[(0.6, 1.0), (0.4, 4.0)]),
    ("bullet", &[(0.4, 1.0), (0.2, 0.25), (0.4, 1.0)]),
    ("hero", &[(0.4, 2.0), (0.2, 0.4), (0.4, 2.0)]),
    ("montage", &[(0.25, 2.0), (0.25, 0.5), (0.25, 2.0), (0.25, 0.5)]),
    // at the markers of the clip, where it has any (`jumps`)
    ("jump_cut", &[(0.3, 1.0), (0.05, JUMP), (0.3, 1.0), (0.05, JUMP), (0.3, 1.0)]),
    ("rewind", &[(1.0, 1.0), (1.0, -4.0), (1.0, 1.0)]),
    ("boomerang", &[(1.0, 1.0), (1.0, -1.0), (1.0, 1.0)]),
];
/// The speed of what is left out: it takes no time.
pub const JUMP: f64 = f64::INFINITY;
pub(crate) const OPS: &[&str] = &["set", "fit", "ramp", "points", "curve", "stretch", "smooth", "freeze", "reset", "quality", "beats"];
pub(crate) const DESC: &str = "op=set(clips, one of: speed (factor, 0.5), percent (50; negative plays backwards), fps (source frames shown per second: 24 of 120 fps media is 20 %), duration (length on the timeline), reverse?, ripple?=true (see ripple_tracks), keep_duration?, preserve_pitch?, mode?) ; fit(clips, to?) the speed at which the clip fills its place: up to the next clip on its track, or to a time ; ramp(clip, preset | segments, smooth?, jump?) several speeds over the same source range: presets slow_in, slow_out, speed_up, flash_in, flash_out, bullet, hero, montage, jump_cut (leaves out 'jump', default 10f, at every marker of the clip, without markers a twentieth at two places), rewind (plays, runs back four times as fast, plays again); segments: [{part: 0..1 of the source, percent}], a negative percent runs back over its part; forward parts less those that run back add up to 1; smooth: length of the transitions on the timeline (default 0.3 s, 0 = steps; shorter where a segment is); what follows ripples ; beats(clips?: none = the pictures of the lowest track, strength? 0..1) the speed goes with the music of the timeline: slow on a beat, fast towards the next one; every clip keeps its place, its length and what it begins and ends with ; points(clip, points:[{t, src, interp, ease}], ripple?=true, dur?, linked?=true) speed ramp: local clip seconds -> source seconds, interp linear|hold|bezier, ease [x1, y1, x2, y2] (each 0..1, default 0.42 0 0.58 1) the inner points of a bezier; the clip ends with the last point and what follows moves, ripple=false keeps its length, dur sets it (without ripple there has to be room); linked sound takes the same ramp ; curve(clip, keys:[{t, percent}], ripple?=true, dur?, linked?=true) speed over time: at local clip seconds t it is percent (negative runs back, 0 stands) and goes evenly from key to key, the first frame stays ; stretch(clip, at, percent, ripple?=true, linked?=true) the stretch between two points of its ramp at that time gets this speed and shows what it shows, the others keep theirs ; smooth(clip, at?, linked?=true) the speed without a corner at the point next to at, at all of them without ; freeze(clip, at) whole clip frozen ; reset(clips) ; quality(clips, mode=nearest|blend|optical_flow|ml, flow_range?, flow_quality?) frames between frames: repeated, blended, made by optical flow, or (ml) by the frame processor of macOS where only one of the two shows something, optical flow where there is none; flow_range=small|medium|large: how far something may move from frame to frame; flow_quality=faster|better|best: how finely motion is estimated.";
pub(crate) fn schema() -> Value {
    obj(json!({"clips": clips_s(), "clip": st("One clip."), "speed": num("Factor, 1 = normal."), "percent": num("100 = normal, negative = backwards."), "fps": num("Source frames shown per second."), "duration": dur_s("Length on the timeline."), "to": time_s(), "preset": en(&PRESETS.iter().map(|p| p.0).collect::<Vec<_>>(), "Ready-made ramp."), "segments": objs("[{part, percent}]"), "smooth": dur_s("Transitions between segments."), "jump": dur_s("preset jump_cut: how much is left out at each place."), "keys": objs("op=curve: [{t, percent}]"), "reverse": boolean("Play backwards."), "ripple": boolean("Ripple later clips (default true)."), "keep_duration": boolean("Keep timeline duration, use more/less source."), "preserve_pitch": boolean("Pitch-corrected audio."), "points": objs("Speed curve."), "dur": dur_s("op=points: new length of the clip."), "linked": boolean("op=points: the linked sound follows (default true)."), "at": time_s(), "strength": num("op=beats: how far the speed goes up and down, 0..1 (default 0.7)."), "mode": en(&["nearest", "blend", "optical_flow", "ml"], "Retime quality."), "flow_range": en(&["small", "medium", "large"], "Optical flow: how far something may move from frame to frame (default medium)."), "flow_quality": en(&["faster", "better", "best"], "Optical flow: how finely motion is estimated (default better)."), "ripple_tracks": crate::ripple::arg(), "timeline": tl_s()}))
}
fn quality(m: &str) -> RetimeMode {
    match m {
        "blend" => RetimeMode::Blend,
        "optical_flow" => RetimeMode::OpticalFlow,
        "ml" => RetimeMode::Ml,
        _ => RetimeMode::Nearest,
    }
}
pub(crate) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "set" if ["percent", "fps", "duration", "mode"].iter().any(|k| a.get(k).is_some()) || a.get("speed").is_none() => set(app, a),
        "fit" => fit(app, a),
        "ramp" => ramp(app, a),
        "beats" => beats(app, a),
        "curve" | "stretch" | "smooth" => course(app, a),
        _ => super::super::edit::speed(app, c, a),
    }
}
fn named(app: &App, a: &Args, seq: &Sequence) -> Result<Vec<Id>> {
    if a.get("clips").is_some() { a.need_clips("clips", app, seq) } else { Ok(vec![a.clip("clip", app, seq)?]) }
}
/// Pictures and their linked sound are one thing: the first of each link.
fn heads(seq: &Sequence, clips: &[Id]) -> Vec<Id> {
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for i in clips {
        if seen.insert(*i) {
            seen.extend(ed::expand_linked(seq, &[*i]));
            out.push(*i)
        }
    }
    out
}
fn set(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = heads(&seq, &named(app, a, &seq)?);
    let given: Vec<&str> = ["speed", "percent", "fps", "duration"].into_iter().filter(|k| a.get(k).is_some()).collect();
    ensure!(given.len() <= 1, "speed, percent, fps and duration say the same thing in different ways: give one ({} were given)", given.join(", "));
    let p0 = app.project();
    let ripple = a.bool("ripple").unwrap_or(true);
    let keep = a.bool("keep_duration").unwrap_or(false);
    let dur = a.dur("duration", seq.rate)?;
    ensure!(dur.is_none() || !keep, "duration sets the length: keep_duration keeps it, give one of them");
    // (clip, factor, backwards)
    let mut plan: Vec<(Id, Option<f64>, Option<bool>)> = vec![];
    for i in &clips {
        let c = seq.clip(*i).context("clip")?;
        let back = a.bool("reverse");
        let one = |x: f64, what: &str| -> Result<(Option<f64>, Option<bool>)> {
            ensure!(x.is_finite() && x.abs() >= 0.01 && x.abs() <= 100.0, "{what} is {:.2} %: the speed must be within 1 % and 10000 %", x * 100.0);
            Ok((Some(x.abs()), back.or(Some(x < 0.0))))
        };
        let (s, r) = match given.first() {
            Some(&"speed") => one(a.f64("speed").context("speed")?, "speed")?,
            Some(&"percent") => one(a.f64("percent").context("percent")? / 100.0, "percent")?,
            Some(&"fps") => {
                let f = a.f64("fps").context("fps")?;
                let rate = match c.kind {
                    ClipKind::Media => p0.media.get(&c.media).and_then(|m| m.info.video.first()).map(|v| v.rate.fps()).filter(|r| *r > 0.0),
                    ClipKind::Compound | ClipKind::Multicam => p0.seq(c.sequence).map(|q| q.rate.fps()),
                    _ => None,
                };
                let rate = rate.with_context(|| format!("{} '{}' has no frame rate: give speed or percent", cid(*i), c.name))?;
                one(f / rate, "fps")?
            }
            Some(_) => (None, back),
            None => {
                ensure!(back.is_some() || a.get("preserve_pitch").is_some() || a.get("mode").is_some() || keep, "set needs speed, percent, fps or duration (or reverse, mode)");
                (Some(c.speed), back.or(Some(c.reverse)))
            }
        };
        plan.push((*i, s, r))
    }
    let (r, info) = edited(app, a, &seq, "Speed", "", |p| {
        let mut out = vec![];
        for (i, s, back) in &plan {
            let was = p.seq(seq.id).and_then(|s| s.clip(*i)).cloned().context("clip")?;
            match (s, dur) {
                (_, Some(d)) => {
                    let back = back.unwrap_or(was.reverse);
                    if back != was.reverse {
                        ed::set_speed(p, seq.id, *i, was.speed, back, ripple, false, true)?
                    }
                    ed::set_lengths(p, seq.id, &[*i], ed::Length::To(d), ed::LengthBy::Speed, ripple, true, false)?;
                }
                (Some(x), _) if (*x, *back) != (was.speed, Some(was.reverse)) || was.freeze || !was.remap.is_empty() || keep => ed::set_speed(p, seq.id, *i, *x, back.unwrap_or(was.reverse), ripple, keep, true)?,
                _ => {}
            }
            if let Some(pp) = a.bool("preserve_pitch") {
                for x in ed::expand_linked(p.seq(seq.id).context("timeline")?, &[*i]) {
                    p.clip_mut(seq.id, x)?.preserve_pitch = pp
                }
            }
            if let Some(m) = a.str("mode") {
                p.clip_mut(seq.id, *i)?.retime = quality(m)
            }
            let now = p.seq(seq.id).and_then(|s| s.clip(*i)).context("clip")?;
            let mut o = json!({"clip": cid(*i), "percent": (if now.reverse { -now.speed } else { now.speed } * 1e6).round() / 1e4, "length_f": seq.rate.to_frame_round(now.dur), "was_f": seq.rate.to_frame_round(was.dur)});
            if let Some(x) = p.seq(seq.id).and_then(|s| cadence(p, s, *i)) {
                o["cadence"] = x
            }
            out.push(o)
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"clips": r})).into())
}
/// How evenly a clip that repeats the pictures of its recording (no frames are made between them) shows them at its speed: a picture held one frame and the next two,
/// by turns, is seen as a stutter. None: every picture is held as long as every other, or frames are made between them.
pub(crate) fn cadence(p: &Project, seq: &Sequence, id: Id) -> Option<Value> {
    let c = seq.clip(id).filter(|c| c.kind == ClipKind::Media && c.retime == RetimeMode::Nearest && !c.freeze && c.remap.len() < 2 && c.speed > 0.0)?;
    let v = p.media.get(&c.media)?.info.video.first().filter(|v| !v.vfr && v.rate.num > 0)?;
    let (src, tl) = (v.rate.fps(), seq.rate.fps());
    // frames of the timeline that each picture is shown
    let per = tl / (src * c.speed);
    let whole = |x: f64| (x - x.round()).abs() < 1e-3;
    if whole(per) || whole(1.0 / per) {
        return None;
    }
    // the even ones beside it: pictures held so many frames each, or so many pictures gone by in each frame
    let (a, b) = if per > 1.0 { (per.floor(), per.ceil()) } else { (1.0 / (1.0 / per).floor(), 1.0 / (1.0 / per).ceil()) };
    let speed = |per: f64| tl / (src * per);
    let mut even = [a, b];
    even.sort_by(|x, y| (speed(*x) - c.speed).abs().total_cmp(&(speed(*y) - c.speed).abs()));
    let r = |x: f64| (x * 1e4).round() / 1e4;
    let how = if per > 1.0 {
        format!("each picture is held {} and {} frames by turns, which is seen as a stutter", per.floor(), per.ceil())
    } else {
        format!("{} and {} pictures go by in a frame by turns, which is seen as a stutter", (1.0 / per).floor(), (1.0 / per).ceil())
    };
    let near = even.iter().map(|x| json!({"percent": r(speed(*x) * 100.0), "frames_per_picture": r(*x)})).collect::<Vec<_>>();
    Some(json!({"frames_per_picture": r(per), "even": false, "note": format!("{how}; at {} % every picture is held as long (speed op=set); mode=blend or optical_flow makes frames between them", near[0]["percent"]), "even_speeds": near}))
}
fn fit(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = heads(&seq, &named(app, a, &seq)?);
    let to = a.time("to", app, &seq)?.map(|t| seq.rate.snap(t));
    ensure!(to.is_none() || clips.len() == 1, "'to' fits one clip, {} were given", clips.len());
    let mut plan = vec![];
    for i in &clips {
        let (t, k, c) = seq.find(*i).context("clip")?;
        let next = t.clips.get(k + 1).map(|n| n.start);
        let end = match to {
            Some(e) => e,
            None => next.with_context(|| format!("nothing follows {} on {}: name the time it should end at (to)", cid(*i), seq.track_label(t.id)))?,
        };
        ensure!(end > c.start, "{} begins at {}: it cannot end at {}", cid(*i), tc(&seq, c.start), tc(&seq, end));
        ensure!(next.is_none_or(|n| end <= n), "{} cannot reach {}: the next clip begins at {}", cid(*i), tc(&seq, end), tc(&seq, next.unwrap_or_default()));
        plan.push((*i, end - c.start, c.dur))
    }
    let (r, info) = edited(app, a, &seq, "Fit to fill", "", |p| {
        let mut out = vec![];
        for (i, d, was) in &plan {
            ed::set_lengths(p, seq.id, &[*i], ed::Length::To(*d), ed::LengthBy::Speed, false, true, false)?;
            let now = p.seq(seq.id).and_then(|s| s.clip(*i)).context("clip")?;
            let mut o = json!({"clip": cid(*i), "percent": (if now.reverse { -now.speed } else { now.speed } * 1e6).round() / 1e4, "length_f": seq.rate.to_frame_round(now.dur), "was_f": seq.rate.to_frame_round(*was)});
            if let Some(x) = p.seq(seq.id).and_then(|s| cadence(p, s, *i)) {
                o["cadence"] = x
            }
            out.push(o)
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"clips": r})).into())
}
/// Points of segments (part of the source, speed; a negative speed runs back over its part), in seconds on the timeline from the head and of the source
/// from the first frame used. Between two segments the speed changes evenly over `smooth` seconds, half of it on each side, never more than a third of a
/// segment; what is left out (`JUMP`) takes no time and is met without a change of speed.
pub(crate) fn ramp_points(span: f64, segments: &[(f64, f64)], smooth: f64) -> Vec<RemapPoint> {
    let jump = |v: f64| v.is_infinite();
    // length of every segment on the timeline if it had its speed throughout
    let len: Vec<f64> = segments.iter().map(|(part, v)| if jump(*v) { 0.0 } else { span * part / v.abs() }).collect();
    let half = |i: usize| match (segments.get(i), segments.get(i + 1)) {
        (Some(a), Some(b)) if !jump(a.1) && !jump(b.1) => (smooth / 2.0).min(len[i] / 3.0).min(len[i + 1] / 3.0),
        _ => 0.0,
    };
    // stretches of one speed as keys of a speed over time; a jump begins a new run of them
    let mut out: Vec<RemapPoint> = vec![];
    let (mut t, mut s) = (0.0, 0.0);
    let mut keys: Vec<(Time, f64)> = vec![];
    let mut from = 0.0;
    let flush = |keys: &mut Vec<(Time, f64)>, out: &mut Vec<RemapPoint>, from: f64, jumps: bool| {
        let mut p = ed::ramps::of_speeds(keys, Time::from_secs(from));
        if let (true, Some(l)) = (jumps, p.last_mut()) {
            // the last picture before the jump stands for the hair of time before it: no frame lies in it
            (l.t, l.interp) = (l.t - Time(1), Interp::Hold);
        }
        out.append(&mut p);
        keys.clear();
    };
    for (i, (part, v)) in segments.iter().enumerate() {
        if jump(*v) {
            if !keys.is_empty() {
                flush(&mut keys, &mut out, from, true);
            }
            s += span * part;
            from = s;
            continue;
        }
        let (before, after) = (if i == 0 { 0.0 } else { half(i - 1) }, half(i));
        let at = Time::from_secs;
        keys.push((at(t + before), *v));
        keys.push((at(t + len[i] - after), *v));
        t += len[i];
        s += span * part * v.signum();
    }
    if !keys.is_empty() {
        flush(&mut keys, &mut out, from, false);
    }
    out
}
/// Jumps over `d` seconds of the source at every place (seconds of the source from the first frame used). A frame (`one`) stands before the next place, or
/// the end: one that is nearer than the jump is long is met all the same.
fn jumps(span: f64, at: &[f64], d: f64, one: f64) -> Vec<(f64, f64)> {
    let mut v: Vec<(f64, f64)> = vec![];
    let mut s = 0.0;
    for a in at {
        // the next place, or the end, is not jumped over
        if *a < s + one * 0.5 || *a >= span - 1e-6 {
            continue;
        }
        let next = at.iter().copied().filter(|x| *x > *a + 1e-6).fold(span, f64::min);
        let over = d.min(next - *a - one);
        if over < one * 0.5 {
            continue;
        }
        v.push(((a - s) / span, 1.0));
        s = *a;
        v.push((over / span, JUMP));
        s += over;
    }
    v.push(((span - s) / span, 1.0));
    v
}
/// No two changes are nearer than this, seconds; nor is one this near to the end of a clip.
const APART: f64 = 0.75;
const FROM_ENDS: f64 = 0.25;
/// Those of the beats that the speed changes on: all, or every second, fourth, eighth one.
fn struck(beats: &[f64]) -> Vec<f64> {
    let mut d: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
    d.sort_by(f64::total_cmp);
    let Some(mid) = d.get(d.len() / 2) else { return beats.to_vec() };
    let n = [1usize, 2, 4, 8].into_iter().find(|n| *mid * *n as f64 >= APART).unwrap_or(8);
    beats.iter().step_by(n).copied().collect()
}
/// What a clip shows when, where its speed goes with beats (of the timeline, in order). None: no beat is in it.
fn with_beats(c: &Clip, rate: FrameRate, beats: &[f64], strength: f64) -> Option<Vec<RemapPoint>> {
    let inside = |b: &f64| *b > c.start.secs() + FROM_ENDS && *b < c.end().secs() - FROM_ENDS;
    let at: Vec<Time> = beats.iter().copied().filter(|b| inside(b)).map(|b| rate.snap(Time::from_secs(b)) - c.start).collect();
    if at.is_empty() {
        return None;
    }
    let (lo, hi) = c.source_range();
    let k = (hi - lo).secs() / c.dur.secs();
    // slow when it is struck, then faster and faster; what is seen of the source between two beats stays the same
    let (slow, fast) = (1.0 - 0.75 * strength, 1.0 + 2.4 * strength);
    let ease = [0.45, 0.45 * slow, 0.75, 1.0 - 0.25 * fast].map(|x| x as f32);
    let one = |t: Time| RemapPoint { t: c.key_origin + t, src: (lo + Time::from_secs(t.secs() * k)).min(hi), interp: Interp::Bezier, ease };
    Some([Time::ZERO].into_iter().chain(at).chain([c.dur]).map(one).collect())
}
fn beats(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let chosen = match a.get("clips").or(a.get("clip")) {
        Some(_) => heads(&seq, &named(app, a, &seq)?),
        None => seq.video.iter().find(|t| !t.muted && t.clips.iter().any(|c| c.has_source())).map_or(vec![], |t| t.clips.iter().map(|c| c.id).collect()),
    };
    let strength = a.f64("strength").unwrap_or(0.7);
    let (found, music) = super::super::story::seen::beats(app, &seq, None);
    let found = found.with_context(|| format!("there is no music with a beat on the timeline: {music}"))?;
    let struck = struck(&found);
    let (mut plan, mut left) = (vec![], vec![]);
    for id in chosen {
        let Some((t, _, c)) = seq.find(id) else { continue };
        let why = match () {
            _ if t.kind != TrackKind::Video || !c.has_source() || c.freeze => Some("is no footage in motion"),
            _ if c.reverse => Some("plays backwards"),
            _ if t.locked => Some("is on a locked track"),
            _ => None,
        };
        match (why, with_beats(c, seq.rate, &struck, strength)) {
            (Some(why), _) => left.push(json!({"clip": cid(id), "why": why})),
            (None, None) => left.push(json!({"clip": cid(id), "why": "has no beat inside"})),
            (None, Some(v)) => plan.push((c.clone(), v)),
        }
    }
    ensure!(!plan.is_empty(), "no clip of these can go with the beat{}", left.first().map_or(String::new(), |x| format!(": {} {}", x["clip"].as_str().unwrap_or(""), x["why"].as_str().unwrap_or(""))));
    let linked = a.bool("linked").unwrap_or(true);
    let (made, info) = edited(app, a, &seq, "Speed to the beat", "", |p| {
        let mut out = vec![];
        for (c, v) in &plan {
            super::super::edit::set_points(p, seq.id, c.id, v.clone(), false, linked, Some(c.dur))?;
            out.push(json!({"clip": cid(c.id), "beats": v.len() - 2}))
        }
        Ok(out)
    })?;
    let mut o = json!({"clips": made, "music": music});
    if !left.is_empty() {
        o["left"] = json!(left)
    }
    Ok(with(info, o).into())
}
fn ramp(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let id = named(app, a, &seq)?;
    ensure!(id.len() == 1, "ramp takes one clip, {} were given", id.len());
    let c = seq.clip(id[0]).context("clip")?.clone();
    ensure!(c.has_source() && !c.freeze, "{} '{}' is no footage in motion: it has no speed", cid(c.id), c.name);
    ensure!(!c.reverse, "{} '{}' plays backwards: make the ramp forwards (speed op=set, reverse=false)", cid(c.id), c.name);
    let segments: Vec<(f64, f64)> = match (a.str("preset"), a.get("segments")) {
        (Some(p), None) => PRESETS.iter().find(|x| x.0 == p).map(|x| x.1.to_vec()).with_context(|| format!("no ramp '{p}'"))?,
        (None, Some(_)) => a
            .list("segments")
            .iter()
            .map(|v| {
                let (part, percent) = (v["part"].as_f64().context("segments need part (0..1 of the source)")?, v["percent"].as_f64().context("segments need percent (100 = normal)")?);
                ensure!(part.is_finite() && part > 0.0 && part <= 1.0, "part {part} is out of range: above 0, at most 1");
                ensure!((1.0..=10_000.0).contains(&percent.abs()), "percent {percent} is out of range: 1 to 10000, or -1 to -10000 to run back");
                Ok((part, percent / 100.0))
            })
            .collect::<Result<_>>()?,
        _ => bail!("ramp needs preset or segments, one of them"),
    };
    ensure!((2..=64).contains(&segments.len()), "a ramp has 2 to 64 segments, {} were given", segments.len());
    let sum: f64 = segments.iter().map(|s| s.0 * s.1.signum()).sum();
    ensure!((sum - 1.0).abs() < 1e-3, "the parts add up to {sum:.3}: they have to add up to 1");
    // what runs back runs over what has been played
    let mut at = 0.0;
    for (part, v) in &segments {
        at += part * v.signum();
        ensure!((-1e-3..=1.0 + 1e-3).contains(&at), "the parts lead to {at:.3} of the source: they have to stay within 0 and 1");
    }
    let smooth = a.dur("smooth", seq.rate)?.map_or(0.3, |t| t.secs());
    ensure!((0.0..=60.0).contains(&smooth), "'smooth' is out of range: 0 to 60 s");
    let (lo, hi) = c.source_range();
    let span = (hi - lo).secs();
    let segments = match a.str("preset") {
        Some("jump_cut") if !c.markers.is_empty() => {
            let mut at: Vec<f64> = c.markers.iter().filter(|m| !m.off).map(|m| ed::at(&c, m)).filter(|t| c.contains(*t)).map(|t| (c.source_time(t) - lo).secs()).collect();
            at.sort_by(f64::total_cmp);
            let d = a.dur("jump", seq.rate)?.unwrap_or(seq.rate.from_frame(10));
            ensure!(d.0 > 0, "'jump' is how much is left out at every place: above 0");
            let v = jumps(span, &at, d.secs(), seq.rate.frame_dur().secs());
            ensure!(v.len() > 1, "inside of what {} shows lies no marker of it that a jump could start from", cid(c.id));
            v
        }
        _ => segments,
    };
    let pts = ramp_points(span, &segments, smooth);
    // whole frames on the timeline: what is left of the last one is not shown, and every stretch has the speed it says
    let total = seq.rate.snap_down(pts.last().map_or(Time::ZERO, |p| p.t) + Time(8));
    ensure!(total >= seq.rate.frame_dur() * 2, "the ramp would be shorter than two frames");
    let points: Vec<RemapPoint> = pts.iter().map(|p| RemapPoint { t: c.key_origin + p.t, src: lo + p.src.clamp(Time::ZERO, hi - lo), ..*p }).collect();
    let n = points.len();
    let ((), info) = edited(app, a, &seq, "Speed ramp", "", |p| super::super::edit::set_points(p, seq.id, c.id, points, true, a.bool("linked").unwrap_or(true), Some(total)))?;
    Ok(with(info, json!({"clip": cid(c.id), "was_f": seq.rate.to_frame_round(c.dur), "length_f": seq.rate.to_frame_round(total), "points": n})).into())
}

/// A ramp as a speed over time, the speed of one of its stretches, its corners.
fn course(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let id = named(app, a, &seq)?;
    ensure!(id.len() == 1, "{} takes one clip, {} were given", a.op(), id.len());
    let c = seq.clip(id[0]).context("clip")?.clone();
    ensure!(c.has_source() && !c.freeze, "{} '{}' is no footage in motion: it has no speed", cid(c.id), c.name);
    let (ripple, linked) = (a.bool("ripple").unwrap_or(true), a.bool("linked").unwrap_or(true));
    let at = a.time("at", app, &seq)?;
    let (points, len, label) = match a.op() {
        "curve" => {
            let most = limits::TIMELINE.secs();
            let keys = a
                .list("keys")
                .iter()
                .map(|v| {
                    let v = crate::check::members("keys", json!({"t": {"type": "number", "minimum": -most, "maximum": most}, "percent": {"type": "number", "minimum": -10_000.0, "maximum": 10_000.0}}), v)?;
                    Ok((Time::from_secs(v["t"].as_f64().context("keys need t (seconds of the clip)")?), v["percent"].as_f64().context("keys need percent (100 = normal)")? / 100.0))
                })
                .collect::<Result<Vec<_>>>()?;
            ensure!((2..=256).contains(&keys.len()), "a curve has 2 to 256 keys, {} were given", keys.len());
            ensure!(keys.windows(2).all(|w| w[0].0 <= w[1].0) && keys.windows(3).all(|w| w[0].0 < w[2].0), "the keys are not in order of time (two at one time are a step)");
            ensure!(keys[0].0 < keys[keys.len() - 1].0, "the keys lie at one time: a curve needs a length");
            // its first key shows what the clip shows there now; of a clip whose head was trimmed behind it the head does
            let first = (c.start + (keys[0].0 - c.key_origin)).clamp(c.start, c.end() - Time(1));
            let (at, shows) = (c.local_time(first), c.source_time(first));
            let len = a.dur("dur", seq.rate)?;
            let made = |keys: &[(Time, f64)]| {
                let p = ed::ramps::of_speeds(keys, Time::ZERO);
                let x = Clip { start: at, dur: Time(1), key_origin: at, remap: p.clone(), ..Default::default() };
                let off = shows - x.source_time(at);
                p.into_iter().map(|x| RemapPoint { src: x.src + off, ..x }).collect::<Vec<_>>()
            };
            let mut points = made(&keys);
            // what is not seen of the curve may lie outside of the media: it is left out
            let p = app.project();
            let end = p.media_item(c.media).map(|m| m.info.duration).or_else(|| p.seq(c.sequence).map(|s| s.duration())).unwrap_or(Time::MAX);
            let beyond = |p: &[RemapPoint]| p.iter().any(|p| p.src.0 < 0 || p.src > end);
            if beyond(&points) {
                let to = if let Some(d) = len { c.key_origin + d } else if ripple { Time::MAX } else { c.key_origin + c.dur };
                let seen = ed::ramps::within(&keys, c.key_origin.max(keys[0].0), to);
                if seen.len() > 1 && !beyond(&made(&seen)) {
                    points = made(&seen)
                }
            }
            (points, len, "Speed curve")
        }
        op => {
            let found = |t: Time| c.remap.iter().rposition(|p| p.t <= t).unwrap_or(0).min(c.remap.len().saturating_sub(2));
            let local = at.map(|t| c.local_time(t));
            ensure!(c.remap.len() > 1, "{} '{}' has no speed ramp: op=set sets its speed, op=ramp, curve or points make a ramp", cid(c.id), c.name);
            if op == "smooth" {
                let inner = 1..c.remap.len() - 1;
                ensure!(!inner.is_empty(), "the ramp of {} has no point between its ends: there is no corner in it", cid(c.id));
                let which = local.and_then(|t| inner.min_by_key(|i| (c.remap[*i].t - t).abs())).map(|i| [i]);
                (ed::ramps::smoothed(&c.remap, which.as_ref().map(|w| &w[..])), Some(c.dur), "Smooth speed")
            } else {
                let t = local.unwrap_or_else(|| c.local_time(app.playhead(&seq)));
                ensure!(t >= c.remap[0].t && t <= c.remap[c.remap.len() - 1].t, "no stretch of the ramp of {} lies at {}: it goes from {} to {}", cid(c.id), tc(&seq, c.start + (t - c.key_origin)), tc(&seq, c.start + (c.remap[0].t - c.key_origin)), tc(&seq, c.start + (c.remap[c.remap.len() - 1].t - c.key_origin)));
                let percent = a.f64("percent").context("stretch needs percent (100 = normal)")?;
                ensure!((1.0..=10_000.0).contains(&percent), "percent {percent} is out of range: 1 to 10000 (a stretch keeps its direction)");
                let i = found(t);
                ensure!(c.remap[i].src != c.remap[i + 1].src, "the clip stands still in this stretch: it has no speed that could be another one (op=points or curve)");
                // what is seen of it stays what is seen, at both ends; behind the last point the clip goes on as it did
                let (p, d) = ed::ramps::stretched(&c.remap, i, ed::ramps::longer(&c.remap, i, percent / 100.0), (c.key_origin, c.key_origin + c.dur));
                (p, Some((seq.rate.snap(c.dur + d)).max(seq.rate.frame_dur())), "Speed of a stretch")
            }
        }
    };
    let n = points.len();
    let ((), info) = edited(app, a, &seq, label, "", |p| super::super::edit::set_points(p, seq.id, c.id, points, ripple && a.op() != "smooth", linked, len))?;
    let now = app.project().seq(seq.id).and_then(|s| s.clip(c.id)).map_or(c.dur, |c| c.dur);
    Ok(with(info, json!({"clip": cid(c.id), "was_f": seq.rate.to_frame_round(c.dur), "length_f": seq.rate.to_frame_round(now), "points": n})).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The speed between points is that of the segments, changes evenly between them, and the whole source is used.
    #[test]
    fn ramps_use_the_whole_source() {
        for (name, seg) in PRESETS {
            for (span, smooth) in [(10.0, 0.3), (2.0, 0.0), (0.5, 1.0), (60.0, 2.0)] {
                let p = ramp_points(span, seg, smooth);
                assert!((p.last().unwrap().src.secs() - span).abs() < 1e-7 && (p[0].t, p[0].src) == (Time::ZERO, Time::ZERO), "{name} {p:?}");
                assert!(p.windows(2).all(|w| w[1].t > w[0].t), "{name} {p:?}");
                // how long it takes: every segment at its speed, whatever the transitions
                let long: f64 = seg.iter().map(|s| if s.1.is_infinite() { 0.0 } else { span * s.0 / s.1.abs() }).sum();
                assert!((p.last().unwrap().t.secs() - long).abs() < 1e-7, "{name}");
                // the speed at every instant, by the segments alone
                let mut t = 0.0;
                let lens: Vec<f64> = seg.iter().map(|s| if s.1.is_infinite() { 0.0 } else { span * s.0 / s.1.abs() }).collect();
                let h = |i: usize| if seg[i].1.is_infinite() || seg[i + 1].1.is_infinite() { 0.0 } else { (smooth / 2.0f64).min(lens[i] / 3.0).min(lens[i + 1] / 3.0) };
                let speed = |x: f64| -> f64 {
                    let mut a = 0.0;
                    for (i, (_, v)) in seg.iter().enumerate() {
                        let b = a + lens[i];
                        if x < b {
                            if i > 0 && x < a + h(i - 1) {
                                let (w, hh) = (seg[i - 1].1, h(i - 1));
                                return w + (v - w) * (x - (a - hh)) / (2.0 * hh);
                            }
                            if i + 1 < seg.len() && x >= b - h(i) {
                                let (w, hh) = (seg[i + 1].1, h(i));
                                return v + (w - v) * (x - (b - hh)) / (2.0 * hh);
                            }
                            return *v;
                        }
                        a = b;
                    }
                    seg[seg.len() - 1].1
                };
                let c = pn_model::Clip { dur: p.last().unwrap().t, remap: p.clone(), ..Default::default() };
                let d = long / 4000.0;
                let mut at = 0.0;
                while t < long - d {
                    let (a, b) = (c.source_time(Time::from_secs(t)), c.source_time(Time::from_secs(t + d)));
                    let near = |x: f64| (0..=8).any(|k| speed(x + d * k as f64 / 8.0) != speed(x) && seg.iter().any(|s| s.1.is_infinite()));
                    let want = (speed(t + 1e-9) + 4.0 * speed(t + d / 2.0) + speed(t + d - 1e-9)) / 6.0;
                    // (an interval with a jump or a step in it has no single speed)
                    let whole = (speed(t + 1e-9) - speed(t + d - 1e-9)).abs() < 0.5 && !near(t);
                    let got = (b - a).secs() / d;
                    if whole && (got - want).abs() > 0.02 + 1e-6 / d {
                        at += 1.0;
                        assert!(at < 12.0, "{name} {span} {smooth} at {t}: {got} instead of {want}");
                    }
                    t += d;
                }
            }
        }
    }
}
