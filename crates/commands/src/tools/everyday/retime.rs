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
];
pub(crate) const OPS: &[&str] = &["set", "fit", "ramp", "points", "freeze", "reset", "quality"];
pub(crate) const DESC: &str = "op=set(clips, one of: speed (factor, 0.5), percent (50; negative plays backwards), fps (source frames shown per second: 24 of 120 fps media is 20 %), duration (length on the timeline), reverse?, ripple?=true (see ripple_tracks), keep_duration?, preserve_pitch?, mode?) ; fit(clips, to?) the speed at which the clip fills its place: up to the next clip on its track, or to a time ; ramp(clip, preset | segments, smooth?) several speeds over the same source range: presets slow_in, slow_out, speed_up, flash_in, flash_out, bullet, hero, montage; segments: [{part: 0..1 of the source (they add up to 1), percent}]; smooth: length of the transitions on the timeline (default 0.3 s, 0 = steps; shorter where a segment is); what follows ripples ; points(clip, points:[{t, src, interp}], ripple?=true, dur?, linked?=true) speed ramp: local clip seconds -> source seconds, interp linear|hold|bezier; the clip ends with the last point and what follows moves, ripple=false keeps its length, dur sets it (without ripple there has to be room); linked sound takes the same ramp ; freeze(clip, at) whole clip frozen ; reset(clips) ; quality(clips, mode=nearest|blend|optical_flow) frames between frames: repeated, blended, or made by optical flow.";
pub(crate) fn schema() -> Value {
    obj(json!({"clips": clips_s(), "clip": st("One clip."), "speed": num("Factor, 1 = normal."), "percent": num("100 = normal, negative = backwards."), "fps": num("Source frames shown per second."), "duration": dur_s("Length on the timeline."), "to": time_s(), "preset": en(&PRESETS.iter().map(|p| p.0).collect::<Vec<_>>(), "Ready-made ramp."), "segments": objs("[{part, percent}]"), "smooth": dur_s("Transitions between segments."), "reverse": boolean("Play backwards."), "ripple": boolean("Ripple later clips (default true)."), "keep_duration": boolean("Keep timeline duration, use more/less source."), "preserve_pitch": boolean("Pitch-corrected audio."), "points": objs("Speed curve."), "dur": dur_s("op=points: new length of the clip."), "linked": boolean("op=points: the linked sound follows (default true)."), "at": time_s(), "mode": en(&["nearest", "blend", "optical_flow"], "Retime quality."), "ripple_tracks": crate::ripple::arg(), "timeline": tl_s()}))
}
fn quality(m: &str) -> RetimeMode {
    match m {
        "blend" => RetimeMode::Blend,
        "optical_flow" => RetimeMode::OpticalFlow,
        _ => RetimeMode::Nearest,
    }
}
pub(crate) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "set" if ["percent", "fps", "duration", "mode"].iter().any(|k| a.get(k).is_some()) || a.get("speed").is_none() => set(app, a),
        "fit" => fit(app, a),
        "ramp" => ramp(app, a),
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
            out.push(json!({"clip": cid(*i), "percent": (if now.reverse { -now.speed } else { now.speed } * 1e6).round() / 1e4, "length_f": seq.rate.to_frame_round(now.dur), "was_f": seq.rate.to_frame_round(was.dur)}))
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"clips": r})).into())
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
            out.push(json!({"clip": cid(*i), "percent": (if now.reverse { -now.speed } else { now.speed } * 1e6).round() / 1e4, "length_f": seq.rate.to_frame_round(now.dur), "was_f": seq.rate.to_frame_round(*was)}))
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"clips": r})).into())
}
/// Points (seconds on the timeline from the head, seconds of the source from the first frame used) of segments with speeds; between two
/// segments the speed changes evenly over `smooth` seconds, half of it on each side, never more than a third of a segment.
pub(crate) fn ramp_points(span: f64, segments: &[(f64, f64)], smooth: f64) -> Vec<(f64, f64)> {
    // length of every segment on the timeline if it had its speed throughout
    let len: Vec<f64> = segments.iter().map(|(part, v)| span * part / v).collect();
    let half: Vec<f64> = (1..segments.len()).map(|i| (smooth / 2.0).min(len[i - 1] / 3.0).min(len[i] / 3.0)).collect();
    let mut pts = vec![(0.0, 0.0)];
    const STEPS: usize = 8;
    let (mut t, mut s) = (0.0, 0.0);
    for (i, (_, v)) in segments.iter().enumerate() {
        let (before, after) = (if i == 0 { 0.0 } else { half[i - 1] }, half.get(i).copied().unwrap_or(0.0));
        let flat = len[i] - before - after;
        t += flat;
        s += flat * v;
        pts.push((t, s));
        if let Some((_, w)) = segments.get(i + 1) {
            // the integral of a speed that goes evenly from v to w
            for k in 1..=STEPS {
                let x = k as f64 / STEPS as f64;
                let d = 2.0 * after;
                pts.push((t + d * x, s + d * (v * x + (w - v) * x * x / 2.0)));
            }
            t += 2.0 * after;
            s += after * (v + w);
        }
    }
    pts.dedup_by(|b, a| b.0 - a.0 < 1e-9);
    // the ramp uses what the clip used, whatever rounding did
    let k = span / pts.last().map_or(1.0, |p| p.1).max(1e-12);
    pts.iter().map(|p| (p.0 * k, p.1 * k)).collect()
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
                ensure!((1.0..=10_000.0).contains(&percent), "percent {percent} is out of range: 1 to 10000");
                Ok((part, percent / 100.0))
            })
            .collect::<Result<_>>()?,
        _ => bail!("ramp needs preset or segments, one of them"),
    };
    ensure!((2..=64).contains(&segments.len()), "a ramp has 2 to 64 segments, {} were given", segments.len());
    let sum: f64 = segments.iter().map(|s| s.0).sum();
    ensure!((sum - 1.0).abs() < 1e-3, "the parts add up to {sum:.3}: they have to add up to 1");
    let smooth = a.dur("smooth", seq.rate)?.map_or(0.3, |t| t.secs());
    ensure!((0.0..=60.0).contains(&smooth), "'smooth' is out of range: 0 to 60 s");
    let (lo, hi) = c.source_range();
    let span = (hi - lo).secs();
    let pts = ramp_points(span, &segments, smooth);
    // whole frames on the timeline: the last point lies on the grid, at most a frame earlier than the source allows
    let total = seq.rate.snap_down(Time::from_secs(pts.last().map_or(0.0, |p| p.0)));
    ensure!(total >= seq.rate.frame_dur() * 2, "the ramp would be shorter than two frames");
    let k = total.secs() / pts.last().map_or(1.0, |p| p.0);
    let origin = c.key_origin.secs();
    let points: Vec<RemapPoint> = pts.iter().map(|(t, s)| RemapPoint { t: Time::from_secs(origin + t * k), src: Time::from_secs(lo.secs() + s.min(span)), interp: Interp::Linear }).collect();
    let n = points.len();
    let ((), info) = edited(app, a, &seq, "Speed ramp", "", |p| super::super::edit::set_points(p, seq.id, c.id, points, true, a.bool("linked").unwrap_or(true), None))?;
    Ok(with(info, json!({"clip": cid(c.id), "was_f": seq.rate.to_frame_round(c.dur), "length_f": seq.rate.to_frame_round(total), "points": n})).into())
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
                assert!((p.last().unwrap().1 - span).abs() < 1e-9 && p[0] == (0.0, 0.0), "{name}");
                assert!(p.windows(2).all(|w| w[1].0 > w[0].0 && w[1].1 > w[0].1), "{name}");
                let v: Vec<f64> = p.windows(2).map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0)).collect();
                let (lo, hi) = seg.iter().fold((f64::MAX, 0.0f64), |(a, b), s| (a.min(s.1), b.max(s.1)));
                assert!(v.iter().all(|x| *x > lo - 1e-6 && *x < hi + 1e-6), "{name} {v:?}");
                assert!((v[0] - seg[0].1).abs() < 1e-6 && (v[v.len() - 1] - seg[seg.len() - 1].1).abs() < 1e-6, "{name}");
                // steps in between are even: no speed is skipped by more than an eighth of the change
                if smooth > 0.0 {
                    let most = seg.windows(2).map(|w| (w[1].1 - w[0].1).abs()).fold(0.0, f64::max) / 8.0 + 1e-6;
                    assert!(v.windows(2).all(|w| (w[1] - w[0]).abs() <= most), "{name} {v:?}");
                }
            }
        }
    }
}
