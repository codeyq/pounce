use super::*;

pub(super) fn tool() -> D {
    D { name: "fade", title: "Fades", zh: "淡入淡出", core: false, ro: false, destr: false, idem: true, ops: &["set", "batch", "to_playhead", "clear", "get"],
        desc: "Fades of pictures (opacity) and sound (level) at the ends of clips. op=set(clips, in?, out?, curve?) lengths on the timeline, of sound to the sample: \"480smp\", \"3ms\" (0 takes it away); ends that are not given stay ; batch(clips of sound, in?, out?, crossfade?, curve_in?, curve_out?) all ends of many clips at once: where a clip stands free its fades, where two of them join a crossfade (whole frames) ; to_playhead(clips, edge=in|out, at?) the fade reaches from that end to the time (default: the playhead), which must lie in the clip ; clear(clips, edge?) ; get(clips). curve: pictures linear (x), s_curve (3x²-2x³), exponential (x²), logarithmic (√x), one for both ends; sound linear, equal_power, s_curve, exponential, logarithmic, curve_in and curve_out may differ. Together the two fades are at most as long as the clip: longer ones are refused with what is possible. linked=true (default false) does the linked clips too.",
        schema: || obj(json!({"clips": clips_s(), "crossfade": dur_s("batch: where two clips join."), "in": dur_s("Fade in."), "out": dur_s("Fade out."), "edge": en(&["in", "out"], "Which end."), "at": time_s(), "curve": st("Curve of both ends."), "curve_in": st("Sound: curve of the fade in."), "curve_out": st("Sound: curve of the fade out."), "linked": boolean("Linked clips too."), "timeline": tl_s()})), run }
}
fn curve(c: &mut Clip, sound: bool, id: &str, v: &str) -> Result<()> {
    let s = if sound { schemas::clip_audio() } else { schemas::clip_video() };
    let d = s.def(id).context("parameter")?;
    ensure!(d.choices.contains(&v), "there is no {} curve '{v}' for {}: use {}", if sound { "sound" } else { "picture" }, if sound { "sound" } else { "pictures" }, d.choices.join(", "));
    let set = if sound { &mut c.audio } else { &mut c.video };
    set.set_json(s, id, &json!(v), None)
}
/// Fades of sound that are no whole frames say by how many samples.
fn between(s: &Sequence, o: &mut Value, x: Time, y: Time) {
    for (k, t) in [("in_smp", x), ("out_smp", y)] {
        let n = pn_model::edit::between_frames(s, t);
        if n != 0 {
            o[k] = json!(n)
        }
    }
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let mut clips = a.need_clips("clips", app, &seq)?;
    if a.bool("linked") == Some(true) {
        clips = pn_model::edit::expand_linked(&seq, &clips)
    }
    let f = |t: Time| seq.rate.to_frame_round(t);
    let sound = |i: Id| seq.find(i).is_some_and(|x| x.0.kind == TrackKind::Audio);
    if a.op() == "get" {
        let rows: Vec<Value> = clips
            .iter()
            .filter_map(|i| seq.clip(*i))
            .map(|c| {
                let cur = if sound(c.id) {
                    json!({"in": c.audio.to_view(schemas::clip_audio(), None)["fade_in_curve"], "out": c.audio.to_view(schemas::clip_audio(), None)["fade_out_curve"]})
                } else {
                    c.video.to_view(schemas::clip_video(), None)["fade_curve"].clone()
                };
                let mut o = json!({"clip": cid(c.id), "in_f": f(c.fade_in), "out_f": f(c.fade_out), "curve": cur, "length_f": f(c.dur)});
                between(&seq, &mut o, c.fade_in, c.fade_out);
                // of a fade that a cut fell into: how long all of it is
                for (k, x, all) in [("in_of_f", c.fade_in_part, c.fade_in_run().1), ("out_of_f", c.fade_out_part, c.fade_out_run().1)] {
                    if x != Beyond::default() {
                        o[k] = json!(f(all))
                    }
                }
                o
            })
            .collect();
        return Ok(json!({"clips": rows}).into());
    }
    if a.op() == "batch" {
        return batch(app, a, &seq, &clips);
    }
    let edge = a.str("edge");
    let mut new: Vec<(Id, Time, Time)> = vec![];
    for i in &clips {
        let c = seq.clip(*i).context("clip")?;
        let (mut x, mut y) = (c.fade_in, c.fade_out);
        match a.op() {
            "set" => {
                let len = |k: &str| -> Result<Option<Time>> {
                    let t = if sound(*i) { a.get(k).and_then(|v| fine(v, &seq)).map(|t| pn_model::edit::on_sample(seq.sample_rate, t)) } else { a.dur(k, seq.rate)?.map(|t| seq.rate.snap(t)) };
                    let Some(t) = t else { ensure!(a.get(k).is_none(), "'{k}': cannot read {}", a.get(k).unwrap_or(&Value::Null)); return Ok(None) };
                    let asked = a.get(k).map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).unwrap_or_default();
                    ensure!(t.0 >= 0, "'{k}': {asked} is negative: a fade cannot be shorter than 0");
                    ensure!(t <= c.dur, "'{k}': {asked} is longer than {} '{}', which has {} frames", cid(*i), c.name, f(c.dur));
                    Ok(Some(t))
                };
                (x, y) = (len("in")?.unwrap_or(x), len("out")?.unwrap_or(y))
            }
            "to_playhead" => {
                let t = seq.rate.snap(a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq)));
                ensure!(t > c.start && t < c.end(), "{} is not inside {} ({} to {})", tc(&seq, t), cid(*i), tc(&seq, c.start), tc(&seq, c.end()));
                match edge.context("to_playhead needs edge=in or edge=out")? {
                    "in" => x = t - c.start,
                    _ => y = c.end() - t,
                }
            }
            _ => {
                if edge != Some("out") {
                    x = Time::ZERO
                }
                if edge != Some("in") {
                    y = Time::ZERO
                }
            }
        }
        ensure!(x + y <= c.dur, "{} '{}' is {} frames long: fades of {} and {} frames do not fit, together they can have {}", cid(*i), c.name, f(c.dur), f(x), f(y), f(c.dur));
        new.push((*i, x, y))
    }
    let (r, info) = app.mutate(a, "Fades", |p| {
        let mut out = vec![];
        for (i, x, y) in &new {
            let s = sound(*i);
            let c = p.clip_mut(seq.id, *i)?;
            // what is set is a whole one; what is not stays what it is
            if *x != c.fade_in || a.get("in").is_some() {
                c.set_fade_in(*x)
            }
            if *y != c.fade_out || a.get("out").is_some() {
                c.set_fade_out(*y)
            }
            if let Some(v) = a.str("curve") {
                for id in if s { vec!["fade_in_curve", "fade_out_curve"] } else { vec!["fade_curve"] } {
                    curve(c, s, id, v)?
                }
            }
            for (k, id) in [("curve_in", "fade_in_curve"), ("curve_out", "fade_out_curve")] {
                if let Some(v) = a.str(k) {
                    ensure!(s, "{}: pictures have one curve for both ends (curve)", cid(*i));
                    curve(c, s, id, v)?
                }
            }
            let mut o = json!({"clip": cid(*i), "in_f": f(*x), "out_f": f(*y)});
            between(&seq, &mut o, *x, *y);
            out.push(o)
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"clips": r})).into())
}
/// Every end of many clips of sound: fades where nothing joins, crossfades where another one of them does.
fn batch(app: &App, a: &Args, seq: &SequenceRef, clips: &[Id]) -> Result<Out> {
    ensure!(["in", "out", "crossfade"].iter().any(|k| a.get(k).is_some()), "give in, out or crossfade");
    let len = |k: &str| -> Result<Option<Time>> {
        let Some(v) = a.get(k) else { return Ok(None) };
        let t = fine(v, seq).map(|t| pn_model::edit::on_sample(seq.sample_rate, t)).with_context(|| format!("'{k}': cannot read {v}"))?;
        ensure!(t.0 >= 0, "'{k}': {v} is negative: a fade cannot be shorter than 0");
        Ok(Some(t))
    };
    let (fade_in, fade_out, cross) = (len("in")?, len("out")?, len("crossfade")?);
    if let Some(x) = cross {
        ensure!(x == seq.rate.snap(x), "'crossfade': whole frames, {} is none", a.get("crossfade").unwrap_or(&Value::Null));
    }
    let mut plan: Vec<(Id, Option<Time>, Option<Time>, bool)> = vec![];
    for id in clips {
        let (t, i, c) = seq.find(*id).context("clip")?;
        ensure!(t.kind == TrackKind::Audio, "{} '{}' is not sound: batch is of clips on audio tracks", cid(*id), c.name);
        ensure!(!t.locked, "track {} is locked", seq.track_label(t.id));
        let joins = |n: Option<&ClipRef>| n.is_some_and(|n| clips.contains(&n.id));
        let (left, right) = (t.adjacent_prev(i).is_some(), t.adjacent_next(i).is_some());
        // a clip that is not meant and joins: the cut stays as it is
        let (x, y) = (fade_in.filter(|_| !left), fade_out.filter(|_| !right));
        let sum = x.unwrap_or(c.fade_in) + y.unwrap_or(c.fade_out);
        ensure!(sum <= c.dur, "{} '{}' is {:.3} s long: its fades would be {:.3} s together", cid(*id), c.name, c.dur.secs(), sum.secs());
        plan.push((*id, x, y, cross.is_some_and(|x| x.0 > 0) && joins(t.adjacent_prev(i))));
    }
    let (r, info) = app.mutate(a, "Batch fades", |p| {
        let mut rows = vec![];
        let mut notes = vec![];
        for (id, x, y, join) in &plan {
            let c = p.clip_mut(seq.id, *id)?;
            if let Some(x) = x {
                c.set_fade_in(*x);
                if let Some(v) = a.str("curve_in").or(a.str("curve")) {
                    curve(c, true, "fade_in_curve", v)?
                }
            }
            if let Some(y) = y {
                c.set_fade_out(*y);
                if let Some(v) = a.str("curve_out").or(a.str("curve")) {
                    curve(c, true, "fade_out_curve", v)?
                }
            }
            let mut o = json!({"clip": cid(*id), "in_smp": x.map(|t| t.to_scale(seq.sample_rate as i64)), "out_smp": y.map(|t| t.to_scale(seq.sample_rate as i64))});
            if let Some(d) = cross.filter(|_| *join) {
                let t = Transition { kind: "audio_fade".into(), dur: d, align: 0.5, ..Default::default() };
                let (t, n) = pn_model::edit::put_transition(p, seq.id, *id, true, t, pn_model::edit::Short::Fit)?;
                o["crossfade_f"] = json!(t.map(|t| seq.rate.to_frame_round(t.dur)));
                notes.extend(n);
            }
            rows.push(o);
        }
        Ok((rows, notes))
    })?;
    Ok(with(info, json!({"clips": r.0, "notes": r.1})).into())
}
