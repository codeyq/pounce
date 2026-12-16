//! `stabilize`: measures the camera of clips, smooths it, and keeps a subject in a narrower frame.
use super::*;
use pn_vision::camera::CameraOptions;
use pn_vision::reframe::{ReframeOptions, ReframePath, sight};
use pn_vision::stabilize::{Settings, Stabilization, find, make};

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    match a.op() {
        "analyze" => analyze(app, c, a, &seq, &clips),
        "set" => set(app, a, &seq, &clips),
        "get" => {
            let v: Vec<Value> = clips.iter().map(|id| get(app, &seq, *id)).collect::<Result<_>>()?;
            Ok(json!({"clips": v}).into())
        }
        "remove" => {
            let (_, info) = app.mutate(a, "Remove stabilisation", |p| {
                for id in &clips {
                    let k = p.clip_mut(seq.id, *id)?;
                    k.stabilization = None;
                    k.video.reset("stab_strength");
                    k.video.reset("stab_zoom");
                }
                Ok(())
            })?;
            Ok(info.into())
        }
        "dolly" => super::dolly::run(app, c, a, &seq, &clips),
        "screen" => super::screen::run(app, c, a, &seq, &clips),
        _ => reframe(app, c, a, &seq, &clips),
    }
}
/// Settings with what the arguments change about the virtual camera.
fn camera(a: &Args, mut s: Stabilize) -> Stabilize {
    match a.str("mode") {
        Some("translation") => s.model = StabModel::Translation,
        Some("perspective") => s.model = StabModel::Perspective,
        Some("gyro") => s.model = StabModel::Gyro,
        Some("perforations") => {
            // the film is held where it lay, unless something else is asked
            s.model = StabModel::Perforations;
            (s.lock, s.smooth) = (true, 0.0)
        }
        Some(_) => s.model = StabModel::Similarity,
        None => {}
    }
    s.smooth = a.f64("smooth").unwrap_or(s.smooth);
    s.lock = a.bool("lock").unwrap_or(s.lock);
    s.max_zoom = a.f64("max_zoom").unwrap_or(s.max_zoom);
    s.adaptive = a.str("zoom_mode").map_or(s.adaptive, |z| z == "adaptive");
    s.rolling_shutter = a.str("rolling_shutter").map_or(s.rolling_shutter, |r| r != "off");
    s
}
/// Whether the footage is of a camera that DJI holds on a gimbal of three axes (Osmo Pocket, Ronin 4D, the drones Mini, Air, Mavic, Inspire, Phantom, Flip:
/// DJI's specifications). The gimbal holds roll and tilt: what the picture shows of them is the parallax of walking past things near and far, and taken out
/// it makes the picture breathe, so such a recording is steadied by its shift alone unless the person names another mode.
fn on_gimbal(f: &Footage) -> bool {
    let meta = &f.media.info.meta;
    let m = |k: &str| meta.get(k).map_or(String::new(), |v| v.to_ascii_lowercase().replace([' ', '-', '_'], ""));
    let dji = m("camera.make").contains("dji") || meta.keys().any(|k| k.starts_with("com.dji.") || k.starts_with("x.dji."));
    let names = ["camera.model", "com.dji.camera.CameraModel", "x.dji.model_code", "x.dji.proto", "encoder"].map(m);
    let is = |w: &&str| names.iter().any(|n| n.contains(*w));
    dji && ["pocket", "pp04", "mini", "air", "mavic", "inspire", "phantom", "flip", "ronin", "zenmuse", "fc8482"].iter().any(is)
        && !["action", "avata", "neo", "osmo360", "nano"].iter().any(is)
}
/// What a measurement of one kind can be used for.
fn serves(measured: StabModel, model: StabModel) -> bool {
    match (measured, model) {
        (StabModel::Gyro, m) | (m, StabModel::Gyro) => m == StabModel::Gyro,
        (StabModel::Perforations, m) | (m, StabModel::Perforations) => m == StabModel::Perforations,
        (m, StabModel::Perspective) => m == StabModel::Perspective,
        _ => true,
    }
}
/// How the rolling shutter is to be measured.
fn readout(a: &Args, f: &Footage, model: StabModel) -> Result<StabReadout> {
    // the rows of a picture that was turned are columns of it now
    // (a recording that says how it turned says it for rows and columns alike)
    let upright = f.stream_info().rotation.rem_euclid(360) == 0 || model == StabModel::Gyro;
    if model == StabModel::Perforations {
        // (film has no rolling shutter)
        ensure!(matches!(a.str("rolling_shutter"), None | Some("off" | "auto")), "rolling_shutter: film that is held by its holes has none");
        return Ok(StabReadout::Off);
    }
    // a run of photos (a time-lapse) moves between its pictures, not while the rows of one are read: a readout measured of it is nothing but its jumps
    let run = f.media.info.container == "image_sequence";
    Ok(match a.str("rolling_shutter") {
        Some("off") => StabReadout::Off,
        None | Some("auto") if run => StabReadout::Off,
        None | Some("auto") if upright => StabReadout::Measure,
        None | Some("auto") => StabReadout::Off,
        Some(ms) => {
            let ms: f64 = ms
                .trim_end_matches("ms")
                .trim()
                .parse()
                .ok()
                .with_context(|| format!("rolling_shutter: '{ms}' is not auto, off or a readout time in ms"))?;
            let x = ms * 1e-3 * f.fps();
            ensure!(x > 0.0 && x <= 1.0, "rolling_shutter: {ms} ms is not between 0 and the frame interval ({:.1} ms)", 1e3 / f.fps());
            ensure!(upright, "the picture of this clip is turned; its rolling shutter cannot be straightened");
            StabReadout::Ms(ms)
        }
    })
}
/// strength and zoom, which are parameters of the clip.
fn values(a: &Args, k: &mut Clip) -> Result<()> {
    let s = schemas::clip_video();
    for (arg, id) in [("strength", "stab_strength"), ("zoom", "stab_zoom")] {
        if let Some(x) = a.get(arg) {
            crate::value::set(&mut k.video, s, id, x, None, None)?
        }
    }
    Ok(())
}
/// The clip with the strength and zoom that the arguments give it.
fn with_values(a: &Args, k: &Clip) -> Result<Clip> {
    let mut k = k.clone();
    values(a, &mut k)?;
    Ok(k)
}
/// The analysis that settings name, when it is in the cache.
fn cached(f: &Footage, s: &Stabilize) -> Option<Arc<Stabilization>> {
    find(f.media.pictured(), f.stream, s).ok()
}
/// `k`: the clip, as it is now: a zoom that is set on it by hand is the one that is used.
fn describe(k: &Clip, f: &Footage, set: &Stabilize, s: &Stabilization, used: (i64, i64)) -> Value {
    let (before, after) = s.shake();
    let conf: Vec<f32> = s.path.motion.iter().skip(1).map(|m| m.confidence).collect();
    let weak = conf.iter().filter(|c| **c < 0.2).count();
    let first = s.path.first;
    let some = || (used.0..=used.1).step_by(((used.1 - used.0) / 200 + 1) as usize);
    let zoom = some().map(|i| s.enlargement(i)).fold(1.0, f64::max);
    let mut o = json!({
        "clip": cid(k.id), "frames": f.span(first, first + s.path.len() as i64 - 1), "settings": set,
        "zoom": round(zoom, 3), "shake_px": {"before": round(before as f64, 2), "after": round(after as f64, 2)},
        "uncovered": (used.0..=used.1).filter(|i| !s.covers(*i)).count(), "weak_frames": weak,
    });
    let cv = schemas::clip_video();
    let (hand, strength) = (k.video.f(cv, schemas::cv::STAB_ZOOM, Time::ZERO) as f64, (k.video.f(cv, schemas::cv::STAB_STRENGTH, Time::ZERO) as f64 / 100.0).clamp(0.0, 1.0));
    if hand > 0.0 || k.video.animated("stab_zoom") {
        // (by hand: the border shows where it is less than the picture needs)
        let short = some().filter(|i| s.covers(*i) && s.needed_at(*i, strength) > hand.max(1.0) * 1.0005).count();
        (o["zoom"], o["zoom_auto"], o["zoom_by_hand"]) = (json!(round(hand, 3)), json!(round(zoom, 3)), json!(true));
        o["border_seen_frames"] = json!(short);
        if k.video.animated("stab_zoom") {
            o["note"] = json!("stab_zoom is keyed: zoom is its value at the head of the clip")
        }
    }
    if s.rolling_shutter() {
        o["readout_ms"] = json!(round(s.path.readout / f.fps() * 1e3, 2))
    }
    // where the crop of max_zoom does not hold all of the correction: the least share of the shift that is kept (where the picture is follows the camera
    // more there), and the share of zoom and roll, the same through a shot
    if let Some(h) = s.held() {
        o["held_by_crop"] = json!({"shift_kept": round(h.shifts, 3), "zoom_roll_kept": round(h.turns, 3)})
    }
    if let Some(g) = &s.gyro {
        let mm = |f: f64| round(f / s.path.aspect * 36.0, 2);
        let (lo, hi) = g.focal.iter().fold((f32::MAX, f32::MIN), |r, f| (r.0.min(*f), r.1.max(*f)));
        o["gyro"] = json!({"from": g.from, "sync_ms": round(g.sync * 1e3, 2), "agrees": g.agrees.map(|x| round(x as f64, 3)), "focal_mm": [mm(lo as f64), mm(hi as f64)], "focal_from": g.focal_from, "axes_from": if g.as_said { "file" } else { "picture" }, "lens": g.lens});
        if g.agrees.is_none() {
            o["warning"] = json!("the picture stands too still to check the readings against it; they are taken as the file says")
        }
    }
    let shots = s.path.shots();
    if shots.len() > 1 {
        o["cuts"] = json!(shots[1..].iter().map(|x| f.at(first + x.0 as i64)).collect::<Vec<_>>())
    }
    o
}
fn get(app: &App, seq: &SequenceRef, id: Id) -> Result<Value> {
    let s = Shot::open(app, seq, id)?;
    let Some(set) = &s.clip.stabilization else { return Ok(json!({"clip": cid(id), "stabilized": false})) };
    Ok(match cached(&s.f, set) {
        Some(x) => describe(&s.clip, &s.f, set, &x, s.used()),
        None => {
            json!({"clip": cid(id), "settings": set, "missing": true, "hint": "the measurement is not on this Mac: stabilize(op=analyze) makes it again with the same settings"})
        }
    })
}
/// Source frames that the transitions of a clip show before its first and after its last one.
fn reach(seq: &Sequence, s: &Shot) -> (i64, i64) {
    let Some((t, i, c)) = seq.find(s.clip.id) else { return (0, 0) };
    let frames = |d: Time| (d.secs() * c.speed * s.f.fps()).ceil() as i64;
    let head = c.head.as_ref().filter(|h| !h.off && t.adjacent_prev(i).is_some()).map_or(0, |h| frames(h.dur.mul_f64(h.align as f64)));
    let next = t.adjacent_next(i).and_then(|n| n.head.clone()).filter(|h| !h.off);
    let tail = next.map_or(0, |h| frames(h.dur.mul_f64(1.0 - h.align as f64)));
    if c.reverse { (tail, head) } else { (head, tail) }
}
fn analyze(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, clips: &[Id]) -> Result<Out> {
    let mut done: Vec<Done> = vec![];
    for (id, (from, to)) in clips.iter().zip(clip_shares(seq, clips)) {
        let s = Shot::open(app, seq, *id)?;
        let part = Part { c, what: format!("analysing {}", s.f.media.name), from, to };
        let used = s.used();
        let (before, after) = reach(seq, &s);
        // what transitions show beside the cuts is part of the shot
        let shown = ((used.0 - before).max(0), (used.1 + after).min(s.f.src.frame_count() - 1));
        let h = a.dur("handles", seq.rate)?.unwrap_or(Time::SECOND).max(Time::ZERO).secs();
        let h = (h * s.f.fps()).round() as i64;
        let again = a.bool("again") == Some(true);
        let old = s.clip.stabilization.as_deref().cloned();
        let mut new = camera(a, old.clone().unwrap_or_default());
        // (what was chosen before stays; a mode that is named is taken)
        let gimbal = old.is_none() && a.str("mode").is_none() && on_gimbal(&s.f);
        if gimbal {
            new.model = StabModel::Translation
        }
        // what was measured is used again when it is enough
        let enough = old.is_some()
            && !again
            && ["rolling_shutter", "focal", "sync"].iter().all(|k| a.get(k).is_none())
            && (new.first..=new.last).contains(&shown.0)
            && (new.first..=new.last).contains(&shown.1)
            && serves(new.measured, new.model);
        if !enough {
            (new.first, new.last) = ((shown.0.min(used.0 - h)).max(0), (shown.1.max(used.1 + h)).min(s.f.src.frame_count() - 1));
            (new.measured, new.readout) = (new.model, readout(a, &s.f, new.model)?);
            if new.model == StabModel::Gyro {
                // (0 goes back to what the file and the picture say)
                new.focal = a.f64("focal").map_or(new.focal, |x| (x > 0.0).then_some(x));
                new.sync = if a.str("sync") == Some("auto") { None } else { a.f64("sync").or(new.sync) };
            } else {
                for k in ["focal", "sync"] {
                    ensure!(a.get(k).is_none(), "{k} is of recorded motion: stabilize(op=analyze, mode=gyro)")
                }
                (new.focal, new.sync) = (None, None)
            }
        }
        Settings::from(&new).check()?;
        let x = match (!again).then(|| cached(&s.f, &new)).flatten() {
            Some(x) => x,
            None => part.run(|ctl| make(&s.f.src, std::path::Path::new(&s.f.media.path), s.f.media.pictured(), s.f.stream, &new, ctl))?,
        };
        part.report(1.0);
        let mut about = describe(&with_values(a, &s.clip)?, &s.f, &new, &x, used);
        if gimbal {
            about["mode_because"] = json!("a camera on a gimbal holds its roll and tilt: what the picture shows of them is parallax, so only the shift is steadied (mode=similarity steadies size and angle too)")
        }
        crate::partial::tell(&about);
        done.push((*id, new, about));
    }
    commit(app, a, seq, "Stabilise", done)
}
fn set(app: &App, a: &Args, seq: &SequenceRef, clips: &[Id]) -> Result<Out> {
    let mut done: Vec<Done> = vec![];
    for id in clips {
        let s = Shot::open(app, seq, *id)?;
        let old = s.clip.stabilization.as_deref().cloned().with_context(|| format!("clip:{id} is not stabilised yet; stabilize(op=analyze) first"))?;
        if let Some(v) = a.str("rolling_shutter") {
            ensure!(
                matches!(v, "off" | "auto"),
                "a known readout time is an input of the measurement: stabilize(op=analyze, rolling_shutter={v}, again=true)"
            )
        }
        let new = camera(a, old.clone());
        // (recorded turns and holes of film are measurements of their own)
        let own = |m: StabModel| matches!(m, StabModel::Gyro | StabModel::Perforations).then_some(m);
        ensure!(
            own(new.model) == own(new.measured),
            "clip:{id} was measured {}; stabilize(op=analyze, mode={}) measures it",
            match new.measured {
                StabModel::Gyro => "as its camera recorded it",
                StabModel::Perforations => "by the holes of its film",
                _ => "in its picture",
            },
            serde_json::to_value(new.model).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
        );
        for k in ["focal", "sync"] {
            ensure!(a.get(k).is_none(), "{k} is an input of the measurement: stabilize(op=analyze, mode=gyro, {k}=...)")
        }
        Settings::from(&new).check()?;
        let x = match find(s.f.media.pictured(), s.f.stream, &new) {
            Ok(x) => x,
            Err(_) if cached(&s.f, &old).is_none() => {
                bail!("the measurement of clip:{id} is not on this Mac; stabilize(op=analyze) makes it again")
            }
            Err(e) => return Err(e),
        };
        let about = describe(&with_values(a, &s.clip)?, &s.f, &new, &x, s.used());
        done.push((*id, new, about));
    }
    commit(app, a, seq, "Stabilisation", done)
}
/// A clip with its settings and what there is to say about it.
type Done = (Id, Stabilize, Value);
fn commit(app: &App, a: &Args, seq: &Sequence, label: &str, done: Vec<Done>) -> Result<Out> {
    let mut left = bound::Left::default();
    let r = app.mutate(a, label, |p| {
        let mut n = 0;
        for (id, set, _) in &done {
            let Some(k) = left.clip(p, seq, *id, bound::Same::Media) else { continue };
            k.stabilization = Some(Box::new(set.clone()));
            values(a, k)?;
            n += 1;
        }
        left.some(n)
    });
    let place = || format!("The measurements of {} clip(s) are on this Mac: stabilize(op=analyze) of the same footage takes them at once", done.len());
    let (_, info) = bound::kept(r, place)?;
    let mut o = with(info, json!({"clips": done.iter().filter(|x| !left.has(x.0)).map(|x| x.2.clone()).collect::<Vec<_>>()}));
    left.say(&mut o);
    Ok(o.into())
}

// ------------------------------------------------------------------ reframe
/// Options of a reframe into a frame of the given shape.
pub(super) fn reframe_options(a: &Args, aspect: f64) -> ReframeOptions {
    let d = ReframeOptions::default();
    ReframeOptions {
        aspect,
        margin: a.f64("margin").unwrap_or(d.margin),
        max_zoom: a.f64("max_zoom").unwrap_or(d.max_zoom),
        pan: a.bool("pan").unwrap_or(d.pan),
        tilt: a.bool("tilt").unwrap_or(d.tilt),
        ..d
    }
}
/// What the reframing is about: everything that was seen (auto), one kind of it, or what is at a point of the timeline's frame, followed.
fn chosen(app: &App, a: &Args, s: &Shot, seen: Vec<pn_vision::reframe::Sighting>, part: &Part) -> Result<Vec<pn_vision::reframe::Sighting>> {
    use pn_vision::reframe::{Interest, Kind, Sighting};
    let kind = match a.str("subject") {
        None | Some("auto") => None,
        Some("face") => Some(Kind::Face),
        Some("person") => Some(Kind::Person),
        Some(_) => Some(Kind::Salient),
    };
    if a.get("point").is_some() {
        let v: Vec<f64> = a.list("point").iter().filter_map(Value::as_f64).collect();
        ensure!(v.len() == 2 && v.iter().all(|x| (0.0..=1.0).contains(x)), "point: [x, y] in fractions of the timeline's frame");
        let i = s.index(app, a, "at")?;
        let q = geom::apply(&s.to_source(i), [v[0], v[1]]).map(|x| x as f32);
        let frame = s.shows[i].2;
        // what was seen there gives the size, else a tenth of the picture around the point
        let near = seen.iter().min_by_key(|x| (x.frame - frame).abs()).and_then(|x| x.interests.iter().filter(|k| k.bounds.contains(q)).min_by(|a, b| a.bounds.area().total_cmp(&b.bounds.area())).copied());
        let b = near.map_or(geom::Box2::centered(q, 0.12, 0.2), |k| k.bounds).clamped();
        let (first, last) = s.used();
        let t = part.run(|ctl| pn_vision::object::track_box(&s.f.src, b, frame, first, last, s.f.view(), ctl, |_| true))?;
        let step = s.f.step(a, 6.0) as usize;
        return Ok(t.samples.iter().step_by(step.max(1)).filter(|x| x.confidence > 0.2).map(|x| Sighting { frame: x.frame, interests: vec![Interest { kind: Kind::Object, bounds: x.bounds, weight: x.confidence.max(0.3) }] }).collect());
    }
    let out = pn_vision::framed::only(&seen, kind, None);
    ensure!(kind.is_none() || out.iter().any(|x| !x.interests.is_empty()), "clip:{}: no {} was seen; subject=auto takes what there is, point=[x, y] what is there", s.clip.id, a.str("subject").unwrap_or(""));
    Ok(out)
}
/// Subjects and cuts of a frame range.
pub(super) fn seen(f: &Footage, a: &Args, first: i64, last: i64, part: &Part) -> Result<(Vec<pn_vision::reframe::Sighting>, Vec<i64>)> {
    let v = part.step(0.0, 0.6, |ctl| sight(&f.src, first, last, f.step(a, 6.0), f.view(), ctl))?;
    let o = CameraOptions { size: 640, features: 140, ..Default::default() };
    let path = part.step(0.6, 1.0, |ctl| pn_vision::camera::analyze(&f.src, first, last, &o, ctl))?;
    Ok((v, path.shots().iter().skip(1).map(|s| first + s.0 as i64).collect()))
}
/// Keys follow the planned move to this many pixels of the timeline.
pub(super) const KEY_PX: f64 = 0.5;
fn reframe(app: &App, c: &Ctx, a: &Args, seq: &SequenceRef, clips: &[Id]) -> Result<Out> {
    let size = (seq.width.max(1) as f64, seq.height.max(1) as f64);
    if let Some(w) = a.str("aspect") {
        let (want, have) = (look::aspect(w)?, size.0 / size.1);
        ensure!(
            (want / have - 1.0).abs() < 0.02,
            "aspect: the timeline is {}x{}, not {w}; change its size first (param_set target=timeline:{} values.size), or let media_analyze(op=reframe) propose keyframes",
            seq.width,
            seq.height,
            seq.id
        );
    }
    let (mut done, mut skipped): (Vec<_>, Vec<(Id, &str)>) = (vec![], vec![]);
    for (id, (from, to)) in clips.iter().zip(clip_shares(seq, clips)) {
        let s = Shot::open(app, seq, *id)?;
        let (sw, sh) = s.f.size();
        let why = if s.clip.stabilization.is_some() {
            Some("is stabilised: what it shows is not where its source says; reframe first or remove the stabilisation")
        } else if (sw / sh / s.aspect() - 1.0).abs() <= 0.02 && a.f64("max_zoom").is_none_or(|z| z <= 1.0) {
            Some("has the shape of the timeline already; give max_zoom to move closer, or change the timeline's size")
        } else {
            None
        };
        // the others are none the worse for it
        if let Some(why) = why {
            ensure!(clips.len() > 1, "clip:{id} {why}");
            skipped.push((*id, why));
            continue;
        }
        let part = Part { c, what: format!("reframing {}", s.f.media.name), from, to };
        let (first, last) = s.used();
        let (v, cuts) = seen(&s.f, a, first, last, &part)?;
        let v = chosen(app, a, &s, v, &part)?;
        let plan = ReframePath::plan(&v, first, last, &cuts, sw / sh, &reframe_options(a, s.aspect()))?;
        let at: Vec<(Time, i64)> = s.shows.iter().map(|x| (x.1, x.2)).collect();
        let mut clip = Clip::clone(&s.clip);
        seq.spell_out(&mut clip);
        let keys = plan.keys(&clip, (sw, sh), size, &at, KEY_PX)?;
        let found = v.iter().filter(|x| !x.interests.is_empty()).count();
        let held = pn_vision::framed::held(&plan, &v);
        let note = json!({"clip": cid(*id), "subject_fits_with_margin": round(plan.kept(), 3), "subject_visible": round(held.visible, 3), "subject_in_safe_area": round(held.centred, 3), "subject_larger_than_frame": round(held.too_large, 3), "samples": v.len(), "samples_with_subject": found, "keys": {"position": keys.position.len(), "zoom": keys.zoom.len()}});
        crate::partial::tell(&note);
        done.push((*id, keys, note));
    }
    if let (true, Some((id, why))) = (done.is_empty(), skipped.first()) {
        bail!("none of the {} clips can be reframed: clip:{id} {why}", skipped.len())
    }
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Reframe", |p| {
        let mut n = 0;
        for (id, k, _) in &done {
            let Some(c) = left.clip(p, seq, *id, bound::Same::Part) else { continue };
            k.apply(c)?;
            n += 1;
        }
        left.some(n)
    });
    let (_, info) = bound::kept(r, || "What was found is not kept: stabilize(op=reframe) looks again".into())?;
    let mut o = with(info, json!({"clips": done.iter().filter(|x| !left.has(x.0)).map(|x| x.2.clone()).collect::<Vec<_>>()}));
    if !skipped.is_empty() {
        o["skipped"] = json!(skipped.iter().map(|(id, why)| json!({"clip": cid(*id), "reason": why})).collect::<Vec<_>>())
    }
    left.say(&mut o);
    Ok(o.into())
}
