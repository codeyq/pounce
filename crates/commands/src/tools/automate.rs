//! Automation of strips: modes, played-in moves, drawing, clearing.
use super::params::{Target, resolve, with_sets};
use super::*;
use pn_model::automation::{self as auto, Merge, Move};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "audio_automation", title: "Mix automation", zh: "混音自动化", core: false, ro: false, destr: true, idem: false, ops: &["list", "mode", "write", "draw", "clear", "follow"],
            desc: "Automation of faders, pan, EQ, dynamics, sends, group faders and effects. op=list(target?) what is automated and in which mode ; mode(targets, mode=read|touch|latch|write|trim) what moving a control does during playback, mode(follow_edits) whether the automation of tracks goes with the clips under it when they are moved, rippled and cut ; write(target, param, points=[[time, value], ...], mode=touch, held=false) writes a move as keyframes (thinned to 0.05 of the unit, so it replays within 0.1 dB): touch goes back to what was there within 0.2 s, latch and write stay, trim adds the values to what is there; held = the move is still going on ; draw(target, param, from, to, v0, v1, shape=line|exp|sine|triangle|square, period?) ; clear(target, param, from?, to?) ; follow(target, object: window:5 (a grade window, which motion_track makes follow something) or clip:12 (a picture whose position is keyed), width=100, from?, to?) writes the pan so that the sound is where that thing is in the frame. Targets: track:A1, bus:B1, master, send:34, group:7, fx:88. Times as everywhere; keyframe(op=...) edits single keys.",
            schema: || obj(json!({"target": st("track:A1, bus:B1, master, send:34, group:7, fx:88."), "targets": strs("Several tracks and buses."), "param": st("volume, pan, level, ..."), "mode": en(&["read", "touch", "latch", "write", "trim"], "Automation mode."), "points": json!({"type": "array", "items": {"type": "array"}, "description": "[[time, value], ...]; times in seconds or as everywhere."}), "held": boolean("The control is still being moved."), "from": time_s(), "to": time_s(), "v0": num("Value at the start."), "v1": num("Value at the end."), "shape": en(&["line", "exp", "sine", "triangle", "square"], "What is drawn."), "period": num("Seconds of one turn of sine, triangle, square."), "object": st("follow: window:5 or clip:12."), "width": num("follow: pan at the edge of the frame, 0..100."), "follow_edits": boolean("mode: automation goes with the clips."), "merge": boolean("Joins the same change of the last second in one undo step."), "timeline": tl_s()})), run }.into(),
    ]
}
fn mixable(t: &Target) -> bool {
    matches!(t, Target::Track(_) | Target::Bus(_) | Target::Master | Target::Send(_) | Target::Vca(_) | Target::Fx(_))
}
fn points(a: &Args, app: &App, seq: &Sequence) -> Result<Move> {
    let l = a.get("points").and_then(|v| v.as_array()).context("points is required: [[time, value], ...]")?;
    ensure!(!l.is_empty() && l.len() <= 200_000, "1 to 200000 points");
    l.iter()
        .map(|p| {
            let p = p.as_array().filter(|p| p.len() == 2).context("a point is [time, value]")?;
            let t = match &p[0] {
                Value::Number(n) => Time::from_secs(n.as_f64().unwrap_or(0.0)),
                v => parse_time(v, app, seq).with_context(|| crate::reasons::time("points", v, seq.rate, "a time"))?,
            };
            ensure!(t >= Time::ZERO, "points: {} is before the beginning of the timeline", p[0]);
            Ok((t, p[1].as_f64().context("a point's value is a number")? as f32))
        })
        .collect()
}
/// Keys of effects on clips count from the clip; everything else in the mixer is timeline time.
fn shift(p: &Project, seq: &Sequence, t: &Target) -> Time {
    super::params::key_time(p, seq, t, Some(Time::ZERO)).unwrap_or(Time::ZERO)
}
/// `from` and `to`. (Under the hand a curve may go past the end; a number behind it is not meant.)
fn span(app: &App, a: &Args, seq: &Sequence) -> Result<(Option<Time>, Option<Time>)> {
    match pn_model::actor() == "person" {
        true => Ok((a.time("from", app, seq)?, a.time("to", app, seq)?)),
        false => crate::there::range(app, a, seq),
    }
}
fn drawn(a: &Args, from: Time, to: Time) -> Result<Move> {
    let (v0, v1) = (a.f64("v0").context("v0 is required")?, a.f64("v1").context("v1 is required")?);
    let dur = (to - from).secs();
    ensure!(dur > 0.0, "the range is empty: from {:.3} s to {:.3} s", from.secs(), to.secs());
    let shape = a.str("shape").unwrap_or("line");
    if shape == "line" {
        return Ok(vec![(from, v0 as f32), (to, v1 as f32)]);
    }
    let period = a.f64("period").unwrap_or(1.0);
    ensure!(period >= 0.02, "the period is at least 0.02 s");
    let n = ((dur * 100.0) as usize).clamp(2, 100_000);
    Ok((0..=n)
        .map(|i| {
            let x = i as f64 / n as f64;
            let turn = (x * dur / period).fract();
            let k = match shape {
                "exp" => if v1 > v0 { x * x } else { 1.0 - (1.0 - x) * (1.0 - x) },
                "sine" => 0.5 - 0.5 * (2.0 * std::f64::consts::PI * turn).cos(),
                "triangle" => 1.0 - (2.0 * turn - 1.0).abs(),
                _ => if turn < 0.5 { 1.0 } else { 0.0 },
            };
            (from + Time::from_secs(x * dur), (v0 + (v1 - v0) * k) as f32)
        })
        .collect())
}
fn list(app: &App, a: &Args, seq: &Sequence) -> Result<Value> {
    let p = app.project();
    let mut all: Vec<(String, Target)> = vec![];
    match a.str("target") {
        Some(t) => {
            let r = resolve(app, seq, t)?;
            ensure!(mixable(&r), "'{t}' has no automation of the mixer; keyframe(op=list) tells its keyframes");
            all.push((t.into(), r))
        }
        None => {
            all.extend(seq.audio.iter().map(|t| (format!("track:{}", seq.track_label(t.id)), Target::Track(t.id))));
            all.extend(seq.buses.iter().map(|b| (format!("bus:{}", seq.bus_label(b.id)), Target::Bus(b.id))));
            all.push(("master".into(), Target::Master));
            all.extend(seq.vcas.iter().map(|v| (format!("group:{}", v.id), Target::Vca(v.id))));
            all.extend(seq.feeds().flat_map(|f| &f.1.sends).map(|s| (format!("send:{}", s.id), Target::Send(s.id))));
            let fx = seq.mix_fx().chain(seq.audio.iter().flat_map(|t| &t.afx));
            all.extend(fx.map(|e| (format!("fx:{}", e.id), Target::Fx(e.id))));
        }
    }
    let one = a.str("target").is_some();
    let mut out = vec![];
    for (name, t) in all {
        let mut draft = (*p).clone();
        let lanes = with_sets(&mut draft, seq.id, &t, |ps, s| {
            Ok(ps
                .iter()
                .filter(|v| v.keys.as_ref().is_some_and(|k| !k.is_empty()))
                .map(|v| {
                    let k = v.keys.as_ref().map(|k| k.as_slice()).unwrap_or_default();
                    let mut o = json!({"param": &*v.id, "unit": s.def(&v.id).map_or("", |d| d.unit), "keys": k.len(), "from": k.first().map(|k| time_json(seq, k.t)), "to": k.last().map(|k| time_json(seq, k.t))});
                    if one {
                        o["points"] = json!(k.iter().take(500).map(|k| json!([k.t.secs(), pn_model::num(k.v[0])])).collect::<Vec<_>>())
                    }
                    o
                })
                .collect::<Vec<Value>>())
        })?;
        let lanes: Vec<Value> = lanes.into_iter().flatten().collect();
        let mode = match t {
            Target::Track(i) | Target::Bus(i) => seq.feed(i).map(|f| f.auto),
            _ => None,
        };
        if one || !lanes.is_empty() || mode.is_some_and(|m| m != AutoMode::Read) {
            out.push(json!({"target": name, "mode": mode.map(|m| m.id()), "automated": lanes}));
        }
    }
    Ok(json!({"automation": out}))
}
/// Where the middle of a window is from the left of the frame, 0..1.
fn window_x(w: &Window, t: Time) -> f64 {
    let s = schemas::window();
    let off = w.params.value(s, "track_pos", t)[0] as f64;
    let pts: Vec<f32> = match w.kind {
        WindowType::Bezier => w.points.iter().skip(1).step_by(3).map(|p| p[0]).collect(),
        _ => w.points.iter().map(|p| p[0]).collect(),
    };
    let x = if pts.is_empty() { w.params.value(s, "center", t)[0] as f64 } else { pts.iter().map(|x| *x as f64).sum::<f64>() / pts.len() as f64 };
    x + off
}
/// The pan goes where something is in the frame: a window of a grade that was tracked, or a picture that moves.
fn follow(app: &App, a: &Args) -> Result<Out> {
    let (seq, p) = (app.seq(a)?, app.project());
    let sid = seq.id;
    let (name, object) = (a.need("target")?, a.need("object")?);
    let t = resolve(app, &seq, name)?;
    ensure!(matches!(t, Target::Track(_) | Target::Bus(_) | Target::Master), "'{name}' has no pan: a track, a bus or the master have one");
    let width = a.f64("width").unwrap_or(100.0);
    ensure!((0.0..=100.0).contains(&width), "width: 0 to 100, not {width}");
    let (from, to) = span(app, a, &seq)?;
    // the clip that it is about, and where the thing is at a time of it
    let vs = schemas::clip_video();
    type Where = Box<dyn Fn(Time) -> f64>;
    let (clip, x, moves): (ClipRef, Where, bool) = match (object.strip_prefix("window:"), object.strip_prefix("clip:")) {
        (Some(w), _) => {
            let w: Id = w.parse().ok().with_context(|| format!("'{object}' is not a window"))?;
            let (owner, _) = super::color::find_window(&p, &seq, w)?;
            let c = seq.clip(owner).cloned().with_context(|| format!("{object} belongs to the grade of the timeline or of a group: only the window of a clip is at a place of the frame that follows"))?;
            let win = c.grade.iter().flat_map(|g| &g.nodes).flat_map(|n| &n.windows).find(|x| x.id == w).cloned().with_context(|| format!("no {object}"))?;
            let moves = win.params.animated("track_pos") || win.params.animated("center");
            (c, Box::new(move |t| window_x(&win, t)), moves)
        }
        (_, Some(c)) => {
            let c: Id = c.parse().ok().with_context(|| format!("'{object}' is not a clip"))?;
            let c = seq.clip(c).cloned().with_context(|| format!("no {object}"))?;
            ensure!(seq.video.iter().any(|t| t.index_of(c.id).is_some()), "{object} is no picture: give a clip on a video track, or window:5");
            let (v, w, moves) = (c.video.clone(), seq.width.max(1) as f64, c.video.animated("position"));
            (c, Box::new(move |t| 0.5 + v.value(vs, "position", t)[0] as f64 / w), moves)
        }
        _ => bail!("object: window:<id> (a grade window) or clip:<id> (a picture), not '{object}'"),
    };
    if !moves {
        crate::value::warn(format!("{object} does not move: the pan stands still at its place; motion_track makes a window follow something"))
    }
    let (lo, hi) = (from.map_or(clip.start, |t| t.max(clip.start)), to.map_or(clip.end(), |t| t.min(clip.end())));
    ensure!(hi > lo, "nothing of clip:{} lies between {} and {}", clip.id, seq.rate.snap(lo).secs(), seq.rate.snap(hi).secs());
    let by = shift(&p, &seq, &t);
    let (f0, f1) = (seq.rate.to_frame(lo), seq.rate.to_frame(hi - Time(1)));
    let pts: Move = (f0..=f1).map(|f| seq.rate.from_frame(f).max(lo)).map(|at| (at + by, (((x(clip.local_time(at)) - 0.5) * 2.0 * width).clamp(-100.0, 100.0)) as f32)).collect();
    let merge = Merge { tol: 0.25, ..Merge::default() };
    let (n, info) = app.mutate(a, "Pan follows", |p| {
        let mut n = None;
        with_sets(p, sid, &t, |ps, s| {
            if s.def("pan").is_some() {
                auto::write(ps, s, "pan", &pts, merge)?;
                n = ps.keys("pan").map(|k| k.len());
            }
            Ok(())
        })?;
        n.with_context(|| format!("{name} has no pan"))
    })?;
    let at = |f: fn(f32, f32) -> f32| pts.iter().map(|p| p.1).reduce(f).unwrap_or(0.0);
    Ok(with(info, json!({"keys": n, "from": time_json(&seq, lo), "to": time_json(&seq, hi), "leftmost": pn_model::num(at(f32::min)), "rightmost": pn_model::num(at(f32::max))})).into())
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let sid = seq.id;
    match a.op() {
        "list" => {
            let mut o = list(app, a, &seq)?;
            o["follow_edits"] = json!(seq.automation_follows);
            return Ok(o.into());
        }
        "follow" => return follow(app, a),
        "mode" if a.get("follow_edits").is_some() => {
            let on = a.bool("follow_edits").context("follow_edits: true or false")?;
            ensure!(a.get("mode").is_none() && a.get("target").is_none() && a.get("targets").is_none(), "follow_edits goes alone: it is for all tracks of the timeline");
            let ((), info) = app.mutate(a, "Automation follows edits", |p| {
                p.seq_mut(sid)?.automation_follows = on;
                Ok(())
            })?;
            return Ok(info.into());
        }
        "mode" => {
            let m = a.need("mode")?;
            let m = AutoMode::parse(m).with_context(|| format!("mode is one of {}", AUTO_MODES.map(|m| m.id()).join(", ")))?;
            let mut names = a.strings("targets");
            names.extend(a.str("target").map(String::from));
            ensure!(!names.is_empty(), "targets is required (track:A1, bus:B1)");
            let ids = names
                .iter()
                .map(|n| match resolve(app, &seq, n)? {
                    Target::Track(i) | Target::Bus(i) if seq.feed(i).is_some() => Ok(i),
                    _ => bail!("'{n}' has no automation mode; tracks with sound and buses have one"),
                })
                .collect::<Result<Vec<Id>>>()?;
            let ((), info) = app.mutate(a, "Automation mode", |p| {
                for i in ids {
                    p.seq_mut(sid)?.feed_mut(i).context("strip")?.auto = m
                }
                Ok(())
            })?;
            return Ok(info.into());
        }
        _ => {}
    }
    let name = a.need("target")?;
    let t = resolve(app, &seq, name)?;
    ensure!(mixable(&t), "'{name}' has no automation of the mixer; keyframe(op=...) animates it");
    let param = a.need("param")?;
    let by = shift(&app.project(), &seq, &t);
    let key = format!("automation:{name}:{param}");
    let key = if a.bool("merge") == Some(true) { key.as_str() } else { "" };
    if a.op() == "clear" {
        let (from, to) = span(app, a, &seq)?;
        let (from, to) = (from.unwrap_or(Time::ZERO) + by, to.map_or(Time(i64::MAX / 8), |t| t + by));
        let (n, info) = app.mutate(a, "Clear automation", |p| {
            let (mut n, mut known, mut keyed) = (0, false, false);
            with_sets(p, sid, &t, |ps, s| {
                if s.def(param).is_some() {
                    (known, keyed) = (true, keyed || ps.animated(param));
                    n += auto::clear(ps, s, param, from, to)?
                }
                Ok(())
            })?;
            ensure!(known, "{name} has no parameter '{param}'");
            ensure!(keyed || pn_model::actor() == "person", "{param} of {name} is not automated: there is nothing to clear");
            Ok(n)
        })?;
        return Ok(with(info, json!({"removed": n})).into());
    }
    let mode = match a.str("mode") {
        Some(m) => AutoMode::parse(m).context("mode: touch, latch, write or trim")?,
        None => AutoMode::Touch,
    };
    let (pts, merge) = if a.op() == "draw" {
        let (from, to) = span(app, a, &seq)?;
        let (from, to) = (from.context("from is required")?, to.context("to is required")?);
        // behind what was drawn goes on what was there
        (drawn(a, from, to)?, Merge { back: Time(1), ..Merge::default() })
    } else {
        let back = if matches!(mode, AutoMode::Latch | AutoMode::Write) { Time::ZERO } else { Merge::default().back };
        (points(a, app, &seq)?, Merge { back, held: a.bool("held").unwrap_or(false), trim: mode == AutoMode::Trim, ..Merge::default() })
    };
    let pts: Move = pts.into_iter().map(|(x, v)| (x + by, v)).collect();
    let (n, info) = app.mutate_key(a, "Automation", key, |p| {
        crate::applies::check(p, &seq, &t, param)?;
        let mut n = None;
        with_sets(p, sid, &t, |ps, s| {
            if let Some(d) = s.def(param) {
                // what is outside of its range is brought into it, and said
                for x in [pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max), pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min)].into_iter().filter(|_| !merge.trim) {
                    crate::value::note(s, d, &[x; 4])
                }
                auto::write(ps, s, param, &pts, merge)?;
                n = ps.keys(param).map(|k| k.len());
            }
            Ok(())
        })?;
        n.with_context(|| format!("{name} has no parameter '{param}'"))
    })?;
    Ok(with(info, json!({"keys": n})).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_engine::Engine;
    use std::sync::Arc;
    #[test]
    fn moves_are_written_drawn_cleared_and_undone() {
        let mut p = Project { next_id: 100, ..Default::default() };
        let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), audio: vec![Arc::new(Track { id: 60, kind: TrackKind::Audio, ..Default::default() })], ..Default::default() });
        p.active_sequence = id;
        let a = App::new(Engine::with(Document::new(p)));
        let call = |tool: &str, v: Value| a.call(&Ctx::none(), tool, v).map(|o| o.json);
        let before = a.engine.doc.snapshot();
        call("audio_bus", json!({"op": "add", "sources": ["A1"], "how": "send", "level": -10})).unwrap();
        call("audio_automation", json!({"op": "mode", "targets": ["track:A1", "bus:B1"], "mode": "touch"})).unwrap();
        let pts: Vec<Value> = (0..=240).map(|i| json!([2.0 + i as f64 / 60.0, -6.0 + 5.0 * (i as f64 / 20.0).sin()])).collect();
        let r = call("audio_automation", json!({"op": "write", "target": "track:A1", "param": "volume", "points": pts})).unwrap();
        assert!(r["keys"].as_u64().unwrap() < 80, "{r}");
        let vol = |t: f64| a.engine.doc.snapshot().active().unwrap().audio[0].audio.float(schemas::track_audio(), "volume", Time::from_secs(t));
        for i in 0..=240 {
            let want = -6.0 + 5.0 * (i as f64 / 20.0).sin();
            assert!((vol(2.0 + i as f64 / 60.0) as f64 - want).abs() <= 0.1);
        }
        assert!(vol(1.0) == 0.0 && vol(7.0) == 0.0);
        // sends and groups too
        let l = call("audio_bus", json!({"op": "list"})).unwrap();
        let send = l["tracks"][0]["sends"][0]["send"].clone();
        call("audio_automation", json!({"op": "draw", "target": send, "param": "level", "from": "1", "to": "3", "v0": -40, "v1": 0})).unwrap();
        let l = call("audio_automation", json!({"op": "list"})).unwrap();
        assert!(l["automation"].as_array().unwrap().len() == 3, "{l}");
        call("audio_automation", json!({"op": "clear", "target": "track:A1", "param": "volume"})).unwrap();
        assert!(!a.engine.doc.snapshot().active().unwrap().audio[0].audio.animated("volume"));
        for (v, words) in [(json!({"op": "write", "target": "track:A1", "param": "nothing", "points": [[0, 1]]}), "no parameter"), (json!({"op": "write", "target": "track:A1", "param": "volume", "points": [[0]]}), "[time, value]"), (json!({"op": "mode", "targets": ["master"], "mode": "touch"}), "no automation mode")] {
            let e = format!("{:#}", call("audio_automation", v).unwrap_err());
            assert!(e.contains(words), "{e}");
        }
        while a.engine.doc.undo() {}
        assert_eq!(*a.engine.doc.snapshot(), *before);
    }
}
