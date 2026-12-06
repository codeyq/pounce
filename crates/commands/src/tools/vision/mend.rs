//! What repairs are told of a clip: `fx` op=stamp (a mark of one frame), dead_pixels (those of a sensor, found in the clip), repair (frames that are replaced),
//! graphic (what a surface or a sky shows); `motion_track` op=surface (a surface that bends, followed).
use super::*;
use pn_vision::frames::{Order, Want, read};
use pn_vision::mask;

/// An effect by its address: its clip, what it is.
fn of(seq: &Sequence, name: &str, kind: &[&str]) -> Result<(Id, Effect)> {
    let (clip, f) = super::super::graphics::fx_of(seq, name)?;
    let e = seq.clip(clip).and_then(|c| c.fx.iter().find(|e| e.id == f)).cloned().with_context(|| format!("there is no {name}"))?;
    ensure!(kind.contains(&e.kind.as_str()), "fx:{f} is of type {}: this is for {}", e.kind, kind.join(" and "));
    Ok((clip, e))
}
fn put(p: &mut Project, sid: Id, clip: Id, fx: Id, f: impl FnOnce(&mut Effect) -> Result<()>) -> Result<()> {
    let c = p.clip_mut(sid, clip)?;
    f(c.fx.iter_mut().find(|e| e.id == fx).with_context(|| format!("there is no fx:{fx}"))?)
}
fn rows(text: &str) -> Vec<Vec<f64>> {
    serde_json::from_str(text).unwrap_or_default()
}
fn text(v: &[Vec<f64>]) -> String {
    serde_json::to_string(v).unwrap_or_default()
}
/// Marks of one frame that are to be mended, by hand.
pub(in crate::tools) fn stamp(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let name = a.need("fx")?;
    let (clip, e) = of(&seq, name, &["dust"])?;
    let s = Shot::open(app, &seq, clip)?;
    let i = s.index(app, a, "at")?;
    let frame = s.shows[i].2;
    let pts = points(a, "points")?;
    ensure!(!pts.is_empty(), "points: places of marks, [[x, y], ...] in fractions of the frame");
    let radius = a.f64("radius").unwrap_or(0.012);
    ensure!((0.001..=0.25).contains(&radius), "radius: 0.001 to 0.25 of the height of the frame, not {radius}");
    let to = s.to_source(i);
    let mut v = rows(e.params.text("stamps"));
    let had = v.len();
    let aspect = s.aspect();
    for p in &pts {
        // the place and the size of it on the picture of the clip
        let (q, r) = (geom::apply(&to, *p), geom::apply(&to, [p[0], p[1] + radius]));
        let size = ((r[0] - q[0]) * aspect).hypot(r[1] - q[1]);
        match a.bool("erase") == Some(true) {
            true => v.retain(|x| x.len() < 4 || x[0] as i64 != frame || ((x[1] - q[0]) * aspect).hypot(x[2] - q[1]) > x[3] + size),
            false => v.push(vec![frame as f64, round(q[0], 5), round(q[1], 5), round(size, 5)]),
        }
    }
    ensure!(a.bool("erase") != Some(true) || v.len() < had, "there is no stamp there in this frame");
    ensure!(v.len() <= 20_000, "more than 20,000 stamps in one effect");
    let here = v.iter().filter(|x| x.first().is_some_and(|f| *f as i64 == frame)).count();
    let sid = seq.id;
    let (_, info) = app.mutate(a, "Dust stamp", |p| put(p, sid, clip, e.id, |f| Ok(f.params.set_text("stamps", &text(&v)))))?;
    Ok(with(info, json!({"fx": format!("fx:{}", e.id), "frame": frame, "at": s.time(i), "stamps_in_frame": here, "stamps": v.len()})).into())
}
/// Pixels that are brighter or darker than everything beside them in every frame, whatever is seen there.
pub(in crate::tools) fn dead_pixels(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let name = a.need("fx")?;
    let (clip, e) = of(&seq, name, &["dead_pixels"])?;
    let s = Shot::open(app, &seq, clip)?;
    let (first, last) = s.used();
    let n = (last - first + 1).min(24);
    ensure!(n >= 3, "the clip has too few frames to tell what is always there from what is seen");
    let (w, h) = s.f.size();
    let size = (w.max(h) as u32).min(8192);
    let part = Part { c, what: "looking for dead pixels".into(), from: 0.0, to: 1.0 };
    let step = ((last - first) / (n - 1)).max(1);
    let found = part.run(|ctl| {
        let mut seen: Option<pn_vision::defects::Defects> = None;
        let mut k = 0;
        read(&s.f.src, Order::new(first, last).every(step as u32), &Want::pixels(size, View::Code), ctl, |f| {
            let p = f.pixels.context("no picture")?;
            seen.get_or_insert_with(|| pn_vision::defects::Defects::new(p.w, p.h)).add(&p);
            k += 1;
            (ctl.progress)((k as f64 / n as f64).min(1.0));
            Ok(k < n)
        })?;
        Ok(seen.map(|d| (d.size(), d.found(256))))
    })?;
    let ((pw, ph), list) = found.context("no frame could be read")?;
    s.f.same()?;
    let (kx, ky) = (w / pw as f64, h / ph as f64);
    let v: Vec<Vec<f64>> = list.iter().map(|(x, y)| vec![((*x as f64 + 0.5) * kx - 0.5).round(), ((*y as f64 + 0.5) * ky - 0.5).round()]).collect();
    let sid = seq.id;
    let (_, info) = app.mutate(a, "Find dead pixels", |p| put(p, sid, clip, e.id, |f| Ok(f.params.set_text("map", &if v.is_empty() { String::new() } else { text(&v) }))))?;
    Ok(with(info, json!({"fx": format!("fx:{}", e.id), "pixels": v, "note": if v.is_empty() { "none stands out in all of the frames that were looked at" } else { "pixels of the recording, counted from 0" }})).into())
}
/// Frames that are replaced by what the good ones beside them say.
pub(in crate::tools) fn repair(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let t = a.need("target")?;
    // the effect, or a clip (whose effect it is, or which gets one)
    let (clip, fx) = if t.starts_with("fx:") {
        let (c, e) = of(&seq, t, &["repair_frame"])?;
        (c, Some(e))
    } else {
        let c = a.clip("target", app, &seq)?;
        (c, seq.clip(c).and_then(|k| k.fx.iter().find(|e| e.kind == "repair_frame")).cloned())
    };
    let k = seq.clip(clip).cloned().with_context(|| format!("no clip:{clip}"))?;
    super::super::comp::pictures(&seq, &[clip])?;
    let one = seq.rate.frame_dur();
    let at = a.time("at", app, &seq)?.unwrap_or_else(|| app.playhead(&seq));
    let at = seq.rate.from_frame(seq.rate.to_frame(at));
    let to = match a.time("to", app, &seq)? {
        Some(t) => seq.rate.from_frame(seq.rate.to_frame(t)),
        None => at,
    };
    ensure!(k.contains(at) && k.contains(to), "at: {} is outside clip:{clip} ({} to {})", tc(&seq, if k.contains(at) { to } else { at }), tc(&seq, k.start), tc(&seq, k.end()));
    ensure!(to >= at, "to: {} is before {}", tc(&seq, to), tc(&seq, at));
    let frames = seq.rate.to_frame(to - at) + 1;
    ensure!(frames <= 100, "{frames} frames: no more than 100 are replaced at once, there is nothing to make them from");
    let off = a.bool("erase") == Some(true);
    ensure!(!off || fx.is_some(), "clip:{clip} has no frame repair");
    let d = schemas::video_fx("repair_frame").context("effect")?;
    let (from, until) = (k.local_time(at), k.local_time(to + one));
    let sid = seq.id;
    let (id, info) = app.mutate(a, if off { "Frames as they were" } else { "Repair frames" }, |p| {
        let id = match &fx {
            Some(e) => e.id,
            None => {
                let id = p.new_id();
                p.clip_mut(sid, clip)?.fx.push(Effect::new(id, "repair_frame"));
                id
            }
        };
        put(p, sid, clip, id, |f| {
            if let Some(by) = a.str("by") {
                f.params.set_json(d, "by", &json!(by), None)?
            }
            let set = &mut f.params;
            // what is replaced at any moment, held from one key to the next
            let was_until = set.value(d, "active", until)[0];

            let key = |t: Time, v: f32| Keyframe { interp: Interp::Hold, ..Keyframe::new(t, v) };
            let inside: Vec<Time> = set.keys("active").into_iter().flat_map(|k| k.iter().map(|k| k.t)).filter(|t| *t >= from && *t <= until).collect();
            for t in inside {
                set.remove_key("active", t, Time::ZERO);
            }
            if set.keys("active").is_none_or(|k| k.iter().all(|k| k.t >= from)) {
                set.add_key(d, "active", key(from.min(Time::ZERO).min(from - Time(1)), 0.0))?
            }
            set.add_key(d, "active", key(from, if off { 0.0 } else { 1.0 }))?;
            set.add_key(d, "active", key(until, was_until))?;
            Ok(())
        })?;
        let s = p.seq(sid).context("timeline")?;
        let k = s.clip(clip).context("clip")?;
        let (first, last) = (pn_render::fx::good_beside(p, s, k, id, at), pn_render::fx::good_beside(p, s, k, id, to));
        let none = |g: Option<[bool; 2]>| g == Some([false; 2]);
        ensure!(off || !none(first) && !none(last), "no good frame would be near {}: frames are made from those beside them that are not replaced, and there are none", tc(s, if none(first) { at } else { to }));
        Ok((id, first.unwrap_or_default()))
    })?;
    let (id, [before, behind]) = id;
    let mut out = json!({"fx": format!("fx:{id}"), "clip": cid(clip), "frames": frames, "from": tc(&seq, at), "replaced": !off});
    // (at the beginning or the end of a recording there are none on one side)
    if !off && !(before && behind) {
        out["note"] = json!(format!("there is no good frame {} them: the one {} them stands there", if before { "behind" } else { "before" }, if before { "before" } else { "behind" }))
    }
    Ok(with(info, out).into())
}
/// What a surface or a sky shows: a medium, or a composition.
pub(in crate::tools) fn graphic(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let (clip, e) = of(&seq, a.need("fx")?, &["surface", "sky"])?;
    let what = a.need("source")?;
    let p = app.project();
    enum Show {
        Media(Id),
        Comp(Id),
        Nothing,
    }
    let show = match (what, what.strip_prefix("media:").and_then(parse_id), what.strip_prefix("comp:").and_then(parse_id)) {
        ("none", ..) => Show::Nothing,
        (_, Some(m), _) => {
            let x = p.media.get(&m).with_context(|| format!("there is no {what}"))?;
            ensure!(x.info.has_video(), "{} has no picture", x.name);
            Show::Media(m)
        }
        (_, _, Some(c)) => {
            p.comp(c).with_context(|| format!("there is no {what}"))?;
            Show::Comp(c)
        }
        _ => bail!("source: '{what}' is neither media:7 nor comp:5 (none takes it away)"),
    };
    let sid = seq.id;
    let (comp, info) = app.mutate(a, "Graphic", |p| {
        let id = match show {
            Show::Nothing => 0,
            Show::Comp(c) => c,
            Show::Media(m) => {
                let name = p.media.get(&m).map_or(String::new(), |x| x.name.clone());
                let id = ed::new_comp(p, &name);
                let n = ed::add_comp_node(p, id, &ed::NewNode { kind: "media".into(), media: m, ..Default::default() })?;
                ed::mutate_comp(p, id, |_, g| {
                    g.output = n;
                    Ok(())
                })?;
                id
            }
        };
        put(p, sid, clip, e.id, |f| {
            f.comp = id;
            if f.kind == "sky" {
                let d = schemas::video_fx("sky").context("effect")?;
                f.params.set_json(d, "from", &json!(if id == 0 { "made" } else { "composition" }), None)?
            }
            Ok(())
        })?;
        if id != 0 {
            // a composition that shows this timeline cannot be in it
            ed::mutate_comp(p, id, |_, _| Ok(()))?
        }
        Ok(id)
    })?;
    Ok(with(info, json!({"fx": format!("fx:{}", e.id), "comp": (comp != 0).then(|| format!("comp:{comp}"))})).into())
}
/// A surface that bends: its corners in one frame, followed through the clip.
pub(in crate::tools) fn surface(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let (clip, fx) = match (a.str("target"), a.get("clip")) {
        (Some(t), _) if t.starts_with("fx:") => {
            let (c, e) = of(&seq, t, &["surface"])?;
            (c, Some(e.id))
        }
        (Some(_), _) => (a.clip("target", app, &seq)?, None),
        _ => (a.clip("clip", app, &seq)?, None),
    };
    let s = Shot::open(app, &seq, clip)?;
    let i = s.index(app, a, "at")?;
    let pts = points(a, "points")?;
    ensure!(pts.len() == 4, "points: the four corners of the surface, [[x, y], ...]: top left, top right, bottom right, bottom left of what is to lie on it");
    let to = s.to_source(i);
    let quad = [0, 1, 2, 3].map(|k| geom::apply(&to, pts[k]).map(|v| round(v, 5) as f32));
    let turn = (0..4).map(|k| { let (p, q) = (quad[k], quad[(k + 1) % 4]); p[0] * q[1] - q[0] * p[1] }).sum::<f32>();
    ensure!(turn.abs() > 2e-3, "points: the four corners enclose nothing");
    // all that the clip shows, or the part that is asked for
    let (x, y) = match a.get("from").is_some() || a.get("to").is_some() {
        true => s.range(app, a)?,
        false => (0, s.shows.len() - 1),
    };
    let frames: Vec<i64> = s.shows[x.min(y)..=x.max(y)].iter().map(|f| f.2).collect();
    let end = s.f.src.frame_count() - 1;
    let (lo, hi) = (frames.iter().min().copied().unwrap_or(0).clamp(0, end), frames.iter().max().copied().unwrap_or(0).clamp(0, end));
    let frame = s.shows[i].2.clamp(0, end);
    ensure!((lo..=hi).contains(&frame), "at: {} is not among the frames that are followed", tc(&seq, s.shows[i].0));
    let o = Outline { of: OutlineOf::Surface, at: None, frame, first: lo, last: hi, size: 1280, quad: Some(quad), ..Default::default() };
    let file = mask::file(s.f.media.pictured(), s.f.stream, &o);
    if a.bool("dry_run") != Some(true) && !file.is_file() {
        let part = Part { c, what: format!("following the surface in {}", s.f.media.name), from: 0.0, to: 1.0 };
        part.run(|ctl| mask::make(&s.f.src, s.f.media.pictured(), s.f.stream, s.f.view(), &o, ctl))?;
    }
    let said = serde_json::to_string(&o)?;
    let sid = seq.id;
    let (id, info) = app.mutate(a, "Follow a surface", |p| {
        let id = match fx {
            Some(id) => id,
            None => {
                let id = p.new_id();
                p.clip_mut(sid, clip)?.fx.push(Effect::new(id, "surface"));
                id
            }
        };
        put(p, sid, clip, id, |f| Ok(f.params.set_text("track", &said)))?;
        Ok(id)
    })?;
    app.engine.playback.invalidate();
    // how sure it is, over time
    let t = mask::MaskTrack::load(&file, s.f.media.pictured()).ok();
    let weak: Vec<Value> = s
        .shows
        .iter()
        .filter(|x| (lo..=hi).contains(&x.2))
        .filter_map(|x| {
            let m = pn_vision::surface::Mesh::of(&t.as_ref()?.get(x.2)?)?;
            let sure = m.sure.iter().filter(|v| **v >= 0.5).count() as f64 / m.sure.len() as f64;
            (sure < 0.5).then(|| json!(tc(&seq, x.0)))
        })
        .collect();
    let mut o = json!({"fx": format!("fx:{id}"), "clip": cid(clip), "from_frame": frame, "frames": hi - lo + 1});
    if !weak.is_empty() {
        o["weak"] = json!(weak.iter().take(40).collect::<Vec<_>>());
        o["note"] = json!("in these frames more than half of it is hidden or not found: it is where its surroundings take it")
    }
    Ok(with(info, o).into())
}
