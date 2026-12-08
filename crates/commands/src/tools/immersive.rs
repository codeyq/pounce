//! `immersive`: pictures of everything around (360), and of two eyes (spatial video).
use super::view;
use super::*;
use pn_model::schemas::SPHERE;
use pn_render::{EYES, Plan, RenderOpts};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![D { name: "immersive", title: "Immersive video", zh: "沉浸式视频", core: false, ro: false, destr: false, idem: true, ops: &["view", "viewer", "reframe", "turn", "place", "off", "stereo", "align", "pair", "patch", "get", "author"],
        desc: "360 video (equirectangular) and spatial video (both eyes). op=view(at?, yaw, pitch, fov, eye?, width?) shows what a 360 timeline has in a direction, as a flat picture, and changes nothing; of a timeline of both eyes the eye left, right, or both: side_by_side, top_bottom (each eye as wide or as high as width), anaglyph (red of the left, green and blue of the right one), difference ; viewer(on, yaw, pitch, fov, eye: left|right|side_by_side|top_bottom|anaglyph|difference|off) turns that of the app to there, or back to everything around, shows an eye or both ; reframe(clips, yaw, pitch, roll, fov, at?) makes 360 clips a flat view (degrees: to the right, up, clockwise, how wide); with at (a time) the values are keys there, so that the view moves ; turn(clips, yaw, pitch, roll, at?) turns everything around in a 360 timeline ; place(clips, yaw, pitch, roll, fov, at?) puts flat clips, titles and pictures into a 360 timeline in a direction, as wide as fov ; off(clips) pictures again ; stereo(clips, convergence, swap, up, roll, size, window_left, window_right, at?) both eyes of clips of a timeline of both: convergence in % of the width (positive: nearer), swap; the right eye brought to the left one: up % of the height, roll degrees clockwise, size %; floating windows: [top, bottom] % of the width black at the left border of the left eye and at the right one of the right eye ; align(clips, at?, converge?) measures how the right eye lies against the left one at a moment and sets up, roll and size so that it lies on it (with converge=true the convergence too, so that the middle depth is on the screen), says how deep the picture is ; pair(left, right?, offset?) two recordings of media (media:<id>) as one of both eyes: the right eye of the left one, offset frames later (default: by their timecodes), without right no longer ; patch(clips, yaw?, pitch?, fov?) a place of everything around to be covered (default the nadir, 60 degrees wide): what these clips show there becomes a flat timeline of its own (as many pixels a degree as the timeline), put back where it was on a track above them; what is put over it in that timeline (paint, a title, a picture, effects) covers the place, the rest stays as it was ; get(clips). A timeline is 360 or has both eyes by timeline(op=settings, values: {sphere: true} or {stereo: true}); {vr180: true} the half in front, as wide as high; renders of it say so in the file. What a file is, when it does not say it: media_set values.projection (equirect, half_equirect, fisheye, flat) and fisheye_fov (degrees its circle sees; two circles side by side in a picture twice as wide as high are the eyes). ; author(path) what macOS reads in a movie for a headset: projection, eyes, the numbers of its lenses; without path: what a movie of the timeline would be, and what it still needs. How it looks in a headset is not verified.",
        schema: || obj(json!({"clips": clips_s(), "at": time_s(), "yaw": num("Degrees to the right."), "pitch": num("Degrees up."), "roll": num("Degrees clockwise."), "fov": num("Width of the view or of what is placed, 5..170 degrees."), "eye": en(&["left", "right", "side_by_side", "top_bottom", "anaglyph", "difference", "off"], "view, viewer: what is shown of a timeline of both eyes; off: what a flat picture shows."), "on": boolean("viewer: false shows everything around again."), "width": int("view: pixels (default 1280)."), "format": en(&["jpeg", "png"], "view: of the picture."), "convergence": num("stereo: % of the width, -10..10."), "swap": boolean("stereo: the eyes change places."), "up": num("stereo: % of the height that the right eye is moved up, -10..10."), "size": num("stereo: % that the right eye is made larger, -10..10."), "window_left": nums("stereo: [top, bottom] % of the width, 0..20."), "window_right": nums("stereo: [top, bottom] % of the width, 0..20."), "converge": boolean("align: the convergence too."), "left": st("pair: the recording of the left eye, media:<id>."), "right": st("pair: that of the right eye; none: not paired any more."), "offset": num("pair: frames of the left one that the right one is later."), "path": st("author: a movie."), "timeline": tl_s()})), run }.into()]
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    if a.op() == "pair" {
        return pair(app, a);
    }
    if let (true, Some(path)) = (a.op() == "author", a.str("path")) {
        return made(&abs_path(path));
    }
    let seq = app.seq(a)?;
    if a.op() == "author" {
        return Ok(to_make(&seq).into());
    }
    if a.op() == "view" {
        return view(app, a, &seq);
    }
    if a.op() == "viewer" {
        return look(app, a, &seq);
    }
    let clips = a.need_clips("clips", app, &seq)?;
    if a.op() == "align" {
        return align(app, a, &seq, &clips);
    }
    if a.op() == "patch" {
        return patch(app, a, &seq, &clips);
    }
    let p = app.project();
    let of = |id: &Id| -> Result<ClipRef> { seq.clip(*id).cloned().with_context(|| format!("clip:{id} is not in this timeline")) };
    if a.op() == "get" {
        let v: Vec<Value> = clips.iter().map(|id| Ok(told(&p, &*of(id)?))).collect::<Result<_>>()?;
        return Ok(json!({"timeline": format!("timeline:{}", seq.id), "sphere": seq.sphere, "stereo": seq.stereo, "clips": v}).into());
    }
    let mut set: Vec<(&str, Value)> = vec![];
    let args: &[(&str, &str)] = match a.op() {
        "stereo" => &[("convergence", "convergence"), ("swap", "swap_eyes"), ("up", "align_vertical"), ("roll", "align_roll"), ("size", "align_zoom"), ("window_left", "window_left"), ("window_right", "window_right")],
        "off" => &[],
        _ => &[("yaw", "look_yaw"), ("pitch", "look_pitch"), ("roll", "look_roll"), ("fov", "look_fov")],
    };
    for (arg, id) in args {
        if let Some(v) = a.get(arg).filter(|v| !v.is_null()) {
            set.push((id, v.clone()))
        }
    }
    let mode = match a.op() {
        "reframe" => Some(1),
        "turn" => Some(2),
        "place" => Some(3),
        "off" => Some(0),
        _ => None,
    };
    for id in &clips {
        let c = of(id)?;
        ensure!(seq.video.iter().any(|t| t.clips.iter().any(|x| x.id == *id)), "clip:{id} is sound: it has no picture");
        let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
        let round = m.map_or_else(|| p.seq(c.sequence).is_some_and(|s| s.sphere), |m| m.around(c.stream) > 0.0);
        match a.op() {
            "reframe" | "turn" => ensure!(round, "clip:{id} '{}' is no 360 picture: media_set values.projection=equirect says that it is one", c.name),
            "place" => ensure!(!round, "clip:{id} '{}' is a 360 picture itself: turn it, or reframe it", c.name),
            "stereo" => ensure!(seq.stereo || m.is_some_and(|m| m.both_eyes(c.stream)), "clip:{id} '{}' has one picture, not one of each eye", c.name),
            _ => {}
        }
        ensure!(matches!(a.op(), "reframe" | "off" | "stereo") || seq.sphere, "'{}' is a flat timeline: timeline(op=settings, values: {{sphere: true}}) makes it one of everything around", seq.name);
    }
    if a.op() == "reframe" && seq.sphere {
        crate::value::warn(format!("'{}' is a 360 timeline: a flat view fills all of it; turn keeps everything around", seq.name))
    }
    let key = a.time("at", app, &seq)?;
    let label = match a.op() {
        "reframe" => "Reframe 360",
        "turn" => "Turn 360",
        "place" => "Place in 360",
        "off" => "360 off",
        _ => "Convergence",
    };
    let sc = schemas::clip_video();
    let (_, info) = app.mutate(a, label, |p| {
        for id in &clips {
            let k = p.clip_mut(seq.id, *id)?;
            let lt = match key {
                Some(t) => {
                    ensure!(k.contains(t), "at: that is not in clip:{id}");
                    Some(k.local_time(t))
                }
                None => None,
            };
            match mode {
                Some(0) => ["sphere", "look_yaw", "look_pitch", "look_roll", "look_fov"].iter().for_each(|i| k.video.reset(i)),
                Some(m) => k.video.set_f(sc, "sphere", m as f32)?,
                None => {}
            }
            for (i, v) in &set {
                crate::value::set(&mut k.video, sc, i, v, lt, None)?;
                // (the first key of it)
                if let (Some(t), Some(n)) = (lt.filter(|_| *i != "swap_eyes" && !k.video.animated(i)), sc.find(i)) {
                    let v = k.video.get(sc, n, t);
                    k.video.set_keys(sc, i, vec![pn_model::params::Keyframe::vec(t, v)])?
                }
            }
        }
        Ok(())
    })?;
    let p = app.project();
    let s = p.seq(seq.id).cloned().context("timeline")?;
    let v: Vec<Value> = clips.iter().filter_map(|id| s.clip(*id)).map(|c| told(&p, c)).collect();
    Ok(with(info, json!({"clips": v})).into())
}
fn told(p: &Project, c: &Clip) -> Value {
    let (s, v) = (schemas::clip_video(), &c.video);
    let x = |id: &str| s.def(id).zip(s.find(id)).map_or(Value::Null, |(d, i)| pn_model::params::value_json(d, &v.get(s, i, c.key_origin)));
    let mut o = json!({"clip": cid(c.id), "is": SPHERE[(v.i(s, schemas::cv::SPHERE, c.key_origin) as usize).min(3)], "yaw": x("look_yaw"), "pitch": x("look_pitch"), "roll": x("look_roll"), "fov": x("look_fov")});
    if let Some(m) = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media) {
        o["degrees_around"] = json!(m.around(c.stream));
        let said = m.sphere_told(c.stream);
        if !said.is_empty() {
            o["projection"] = json!(said)
        }
        if m.both_eyes(c.stream) {
            o["convergence"] = x("convergence");
            o["swap"] = x("swap_eyes");
            if let Some(e) = m.info.video.get(c.stream as usize).and_then(|v| v.stereo) {
                o["baseline_mm"] = json!(e.baseline as f64 / 1000.0);
                o["field_of_view"] = json!(e.field_of_view as f64 / 1000.0);
                o["hero"] = json!(["", "left", "right"][e.hero.min(2) as usize]);
            }
        }
    }
    o
}
/// The viewer of the app looks somewhere; nothing of the project changes.
fn look(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let pb = &app.engine.playback;
    let v = pb.view();
    let eye = match a.str("eye") {
        None => v.eye,
        Some("off") => 0,
        Some(e) => eye_of(e)?,
    };
    ensure!(eye == 0 || seq.stereo, "'{}' has one picture, not one of each eye: timeline(op=settings, values: {{stereo: true}})", seq.name);
    let turns = ["yaw", "pitch", "fov"].iter().any(|k| a.get(k).is_some());
    let on = a.bool("on").unwrap_or(v.look.is_some() || turns);
    ensure!(!on || seq.sphere || !turns, "'{}' is a flat timeline: there is one direction to look in", seq.name);
    let was = v.look.unwrap_or([0.0, 0.0, 90.0]);
    let num = |k: &str, d: f32, r: [f64; 2]| -> Result<f32> {
        let x = a.f64(k).unwrap_or(d as f64);
        ensure!((r[0]..=r[1]).contains(&x), "{k} {x} is outside of {}..{}", r[0], r[1]);
        Ok(x as f32)
    };
    let to = [num("yaw", was[0], [-3600.0, 3600.0])?, num("pitch", was[1], [-90.0, 90.0])?, num("fov", was[2], [5.0, 170.0])?];
    pb.set_look((on && seq.sphere).then_some(to), eye);
    Ok(json!({"on": on && seq.sphere, "yaw": to[0], "pitch": to[1], "fov": to[2], "eye": if eye == 0 { "off" } else { EYES[eye as usize] }}).into())
}
/// The number of an eye, or of both in one picture (`RenderOpts::eye`).
fn eye_of(e: &str) -> Result<u8> {
    EYES.iter().skip(1).position(|x| *x == e).map(|i| i as u8 + 1).with_context(|| format!("eye: {e} is none of {}", EYES[1..].join(", ")))
}
/// Two recordings as one of both eyes: the second is the right eye of the first.
fn pair(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let left = a.id("left")?;
    let l = p.media.get(&left).with_context(|| format!("media:{left} is not in the project"))?;
    ensure!(l.info.has_video(), "'{}' has no picture", l.name);
    ensure!(!l.spatial(0), "'{}' has both eyes in its file already", l.name);
    let Some(right) = a.get("right").filter(|v| !v.is_null()).map(|_| a.id("right")).transpose()? else {
        ensure!(l.decode.right_eye.is_some(), "'{}' is paired with no recording of the right eye", l.name);
        let (_, info) = app.mutate(a, "Unpair Eyes", |p| {
            p.media_mut(left)?.decode.right_eye = None;
            Ok(())
        })?;
        return Ok(with(info, json!({"left": format!("media:{left}"), "right": Value::Null})).into());
    };
    ensure!(right != left, "a recording is the right eye of another one, not of itself");
    let r = p.media.get(&right).with_context(|| format!("media:{right} is not in the project"))?;
    ensure!(r.info.has_video(), "'{}' has no picture", r.name);
    ensure!(!r.spatial(0), "'{}' has both eyes in its file already", r.name);
    ensure!(r.decode.right_eye.is_none(), "'{}' is the left eye of another pair: pair(left: media:{right}) without right parts them", r.name);
    if let Some(o) = p.media.values().find(|m| m.id != left && m.decode.right_eye.is_some_and(|e| e.media == right)) {
        bail!("'{}' is the right eye of '{}' already: pair(left: media:{}) without right parts them", r.name, o.name, o.id)
    }
    let (lv, rv) = (&l.info.video[0], &r.info.video[0]);
    let mut warnings = vec![];
    if (lv.width, lv.height) != (rv.width, rv.height) {
        warnings.push(format!("the eyes are not of one size ({}×{} and {}×{}): the right one is fitted into the frame as any picture", lv.width, lv.height, rv.width, rv.height))
    }
    if !l.info.is_still() && !r.info.is_still() && lv.rate != rv.rate {
        warnings.push(format!("the eyes have other rates ({} and {} frames a second): the right one shows its frame of each moment", lv.rate.fps(), rv.rate.fps()))
    }
    let tc = |m: &MediaItem| m.decode.start_tc.or(m.info.start_tc).map(|f| m.info.tc_rate.unwrap_or(m.info.video[0].rate).from_frame(f));
    let (offset, by) = match (a.f64("offset"), tc(l), tc(r)) {
        (Some(n), _, _) => {
            ensure!(n.is_finite() && n.abs() <= 1e7, "offset: {n} frames is not a number of frames");
            (lv.rate.frame_dur() * n.round() as i64, "given")
        }
        (None, Some(a), Some(b)) => (a - b, "timecode"),
        _ => (Time::ZERO, "none"),
    };
    let (_, info) = app.mutate(a, "Pair Eyes", |p| {
        p.media_mut(left)?.decode.right_eye = Some(pn_model::around::RightEye { media: right, offset });
        Ok(())
    })?;
    let frames = (offset.0 as f64 / lv.rate.frame_dur().0.max(1) as f64 * 1000.0).round() / 1000.0;
    let mut v = json!({"left": format!("media:{left}"), "right": format!("media:{right}"), "offset": frames, "by": by});
    if !warnings.is_empty() {
        v["warnings"] = json!(warnings)
    }
    Ok(with(info, v).into())
}
/// How the right eye of clips lies against the left one, measured at a moment and mended: what is measured is what the clip shows without what was
/// mended before.
fn align(app: &App, a: &Args, seq: &SequenceRef, clips: &[Id]) -> Result<Out> {
    ensure!(seq.stereo, "'{}' has one picture, not one of each eye: timeline(op=settings, values: {{stereo: true}})", seq.name);
    let at = a.time("at", app, seq)?;
    let converge = a.bool("converge").unwrap_or(false);
    let sc = schemas::clip_video();
    let (w, h) = pn_engine::Engine::fit_size(seq, 1920, 1920);
    let mut found = vec![];
    for id in clips {
        let c = seq.clip(*id).cloned().with_context(|| format!("clip:{id} is not in this timeline"))?;
        ensure!(seq.video.iter().any(|t| t.clips.iter().any(|x| x.id == *id)), "clip:{id} is sound: it has no picture");
        let t = match at {
            Some(t) => {
                ensure!(c.contains(t), "at: that is not in clip:{id}");
                t
            }
            None if c.contains(app.playhead(seq)) => app.playhead(seq),
            None => c.start,
        };
        // the clip as it was recorded: nothing of the eyes is mended, they are not shifted
        let mut q = Project::clone(&app.project());
        let mut s = Sequence::clone(seq);
        let k = s.clip_mut(*id).context("clip")?;
        for i in ["align_vertical", "align_roll", "align_zoom", "convergence"] {
            k.video.reset(i)
        }
        let s = Arc::new(s);
        q.sequences.insert(s.id, s.clone());
        let q = Arc::new(q);
        let eye = |e: u8| -> Result<pn_vision::image::Gray> {
            let pic = app.engine.picture(&Plan::build(&q, &s, seq.rate.snap_down(t), &RenderOpts { eye: e, only: Some(*id), ..RenderOpts::new(w, h) }))?;
            let i = &pic.image;
            Ok(pn_vision::image::Gray::new(i.w as usize, i.h as usize, i.px.iter().map(|p| ((0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).clamp(0.0, 1.0) * 65535.0).round() as u16).collect()))
        };
        let m = pn_vision::stereo::misalign(&eye(1)?, &eye(2)?).map_err(|e| anyhow!("{e}")).with_context(|| format!("clip:{id} '{}' cannot be aligned", c.name))?;
        found.push((*id, m));
    }
    let (_, info) = app.mutate(a, "Align Eyes", |p| {
        for (id, m) in &found {
            let k = p.clip_mut(seq.id, *id)?;
            let [up, roll, size] = m.correction(h as f64);
            for (i, v) in [("align_vertical", up), ("align_roll", roll), ("align_zoom", size)] {
                ensure!(v.abs() <= 10.0, "clip:{id}: the eyes lie too far apart to be brought together ({i} would be {v:.2}, 10 at most): are they of one moment and of one scene?");
                k.video.reset(i);
                k.video.set_f(sc, i, v as f32)?
            }
            if converge {
                k.video.reset("convergence");
                k.video.set_f(sc, "convergence", (m.across[1] / w as f64 * 100.0).clamp(-10.0, 10.0) as f32)?
            }
        }
        Ok(())
    })?;
    let pct = |x: f64| (x / w as f64 * 1e4).round() / 100.0;
    let v: Vec<Value> = found
        .iter()
        .map(|(id, m)| {
            let [up, roll, size] = m.correction(h as f64);
            let r = |x: f64| (x * 1e4).round() / 1e4;
            json!({"clip": cid(*id), "up": r(up), "roll": r(roll), "size": r(size), "left_after": r(m.rest / h as f64 * 100.0), "places": m.points.0,
                   "depth": {"nearest": pct(m.across[0]), "middle": pct(m.across[1]), "farthest": pct(m.across[2])}})
        })
        .collect();
    Ok(with(info, json!({"clips": v, "units": "up and left_after: % of the height; depth: % of the width that the right eye lies to the right, as recorded"})).into())
}
/// A place of everything around, to be covered: what the clips show there as a flat timeline (a view of a timeline of them alone, of everything around), put
/// back into that place. Without anything over it, it is what was there.
fn patch(app: &App, a: &Args, seq: &SequenceRef, clips: &[Id]) -> Result<Out> {
    ensure!(seq.sphere, "'{}' is a flat timeline: there is no place of everything around to cover", seq.name);
    let num = |k: &str, d: f64, r: [f64; 2]| -> Result<f64> {
        let v = a.f64(k).unwrap_or(d);
        ensure!((r[0]..=r[1]).contains(&v), "{k} {v} is outside of {}..{}", r[0], r[1]);
        Ok(v)
    };
    let (yaw, pitch, fov) = (num("yaw", 0.0, [-3600.0, 3600.0])?, num("pitch", -90.0, [-90.0, 90.0])?, num("fov", 60.0, [5.0, 170.0])?);
    let p = app.project();
    let mut taken = vec![];
    for id in clips {
        let c = seq.clip(*id).cloned().with_context(|| format!("clip:{id} is not in this timeline"))?;
        let track = seq.video.iter().position(|t| t.clips.iter().any(|x| x.id == *id)).with_context(|| format!("clip:{id} is sound: it has no picture"))?;
        let m = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
        let round = m.map_or_else(|| p.seq(c.sequence).is_some_and(|s| s.sphere), |m| m.around(c.stream) > 0.0);
        ensure!(round && c.video.i(schemas::clip_video(), schemas::cv::SPHERE, c.key_origin) == 2, "clip:{id} '{}' is not everything around as it is turned in this timeline: turn(clips) makes it so", c.name);
        taken.push((track, c));
    }
    let from = taken.iter().map(|x| x.1.start).min().context("clips")?;
    let to = taken.iter().map(|x| x.1.end()).max().context("clips")?;
    let top = taken.iter().map(|x| x.0).max().unwrap_or(0);
    // as many pixels a degree as the timeline has
    let side = (((seq.height as f64 * fov / 180.0).round() as u32).clamp(64, 8192) + 1) & !1;
    let sc = schemas::clip_video();
    let (mut made, mut place, mut flat) = (0, 0, 0);
    let (_, info) = app.mutate(a, "Patch 360", |p| {
        // everything around of these clips alone, where they are
        let around = pn_model::edit::new_sequence(p, &format!("{} · around", seq.name), seq.rate, seq.width, seq.height, taken.len(), 0)?;
        let mut copies = vec![];
        for (_, c) in &taken {
            let mut k = Clip::clone(c);
            (k.id, k.link) = (p.new_id(), 0);
            copies.push(k)
        }
        {
            let s = p.seq_mut(around)?;
            (s.sphere, s.vr180, s.stereo) = (true, seq.vr180, seq.stereo);
            for (t, k) in s.video.iter_mut().zip(copies) {
                Arc::make_mut(t).clips.push(Arc::new(k))
            }
        }
        // the place, flat
        flat = pn_model::edit::new_sequence(p, &format!("Patch {yaw}° {pitch}°"), seq.rate, side, side, 2, 0)?;
        let view = p.new_id();
        let mut v = Clip { id: view, kind: ClipKind::Compound, sequence: around, name: format!("{} · around", seq.name), start: Time::ZERO, dur: to - from, src_in: from, ..Default::default() };
        for (k, x) in [("sphere", 1.0), ("look_yaw", yaw), ("look_pitch", pitch), ("look_fov", fov)] {
            v.video.set_f(sc, k, x as f32)?
        }
        {
            let s = p.seq_mut(flat)?;
            s.stereo = seq.stereo;
            Arc::make_mut(&mut s.video[0]).clips.push(Arc::new(v))
        }
        // and back where it was, above the clips
        place = p.new_id();
        let mut q = Clip { id: place, kind: ClipKind::Compound, sequence: flat, name: format!("Patch {yaw}° {pitch}°"), start: from, dur: to - from, ..Default::default() };
        for (k, x) in [("sphere", 3.0), ("look_yaw", yaw), ("look_pitch", pitch), ("look_fov", fov)] {
            q.video.set_f(sc, k, x as f32)?
        }
        let s = p.seq_mut(seq.id)?;
        let free = (top + 1..s.video.len()).find(|i| s.video[*i].clips.iter().all(|c| c.end() <= from || c.start >= to));
        let i = match free {
            Some(i) => i,
            None => {
                made = pn_model::edit::add_track(p, seq.id, TrackKind::Video, None, "")?;
                p.seq(seq.id).context("timeline")?.video.iter().position(|t| t.id == made).context("track")?
            }
        };
        let s = p.seq_mut(seq.id)?;
        let t = Arc::make_mut(&mut s.video[i]);
        let at = t.clips.iter().position(|c| c.start >= to).unwrap_or(t.clips.len());
        t.clips.insert(at, Arc::new(q));
        Ok(())
    })?;
    let mut v = json!({"patch": cid(place), "timeline": format!("timeline:{flat}"), "size": [side, side], "look": {"yaw": yaw, "pitch": pitch, "fov": fov}});
    if made != 0 {
        v["track"] = json!(format!("track:{made}"))
    }
    Ok(with(info, v).into())
}
/// What a timeline has in a direction, or for an eye.
fn view(app: &App, a: &Args, seq: &SequenceRef) -> Result<Out> {
    let t = match a.time("at", app, seq)? {
        Some(t) => crate::there::inside(seq, t)?,
        None => app.playhead(seq),
    };
    let num = |k: &str, d: f64, r: [f64; 2]| -> Result<f64> {
        let v = a.f64(k).unwrap_or(d);
        ensure!((r[0]..=r[1]).contains(&v), "{k} {v} is outside of {}..{}", r[0], r[1]);
        Ok(v)
    };
    let width = num("width", 1280.0, [64.0, 4096.0])? as u32;
    let (yaw, pitch, fov) = (num("yaw", 0.0, [-3600.0, 3600.0])?, num("pitch", 0.0, [-90.0, 90.0])?, num("fov", 90.0, [5.0, 170.0])?);
    let eye = a.str("eye");
    ensure!(seq.sphere || ["yaw", "pitch", "fov"].iter().all(|k| a.get(k).is_none()), "'{}' is a flat timeline: there is one direction to look in", seq.name);
    ensure!(seq.stereo || eye.is_none(), "'{}' has one picture, not one of each eye: timeline(op=settings, values: {{stereo: true}})", seq.name);
    let (w, h) = if seq.sphere { (width, (width * 9 / 16).max(2)) } else { pn_engine::Engine::fit_size(seq, width, 4096) };
    let e = eye.map(eye_of).transpose()?.unwrap_or(0);
    // (side by side and above each other: each eye as large as one picture)
    let (w, h) = match e {
        3 => (w * 2, h),
        4 => (w, h * 2),
        _ => (w, h),
    };
    let o = RenderOpts { look: seq.sphere.then_some([yaw as f32, pitch as f32, fov as f32]), eye: e, ..view::opts(a, w, h) };
    let pic = app.engine.picture(&Plan::build(&app.project(), seq, seq.rate.snap_down(t), &o))?;
    let mut v = json!({"timeline": format!("timeline:{}", seq.id), "at": time_json(seq, t), "size": [pic.image.w, pic.image.h]});
    if seq.sphere {
        v["look"] = json!({"yaw": yaw, "pitch": pitch, "fov": fov})
    }
    if let Some(e) = eye {
        v["eye"] = json!(e)
    }
    view::told(&mut v, &pic);
    Ok(Out { json: v, images: vec![view::pack(&pic.image, a, format!("{} {}", seq.name, tc(seq, t)))?] })
}
/// What nobody has looked at.
const UNVERIFIED: &str = "what macOS reads in the file; how it looks in a headset was not verified";
/// What a movie is for a headset, as macOS reads it.
fn made(path: &std::path::Path) -> Result<Out> {
    ensure!(path.is_file(), "{} is not there", path.display());
    let m = pn_media::read_by_system(path).with_context(|| path.display().to_string())?;
    let word = |k: &str| m.get(k).and_then(Value::as_str);
    let yes = |k: &str| m.get(k) == Some(&json!(true));
    let projection = match word("ProjectionKind") {
        None | Some("Rectilinear") => "flat",
        Some("Equirectangular") => "360",
        Some("HalfEquirectangular") => "vr180",
        Some("ParametricImmersive") => "lens",
        Some("AppleImmersiveVideo") => "apple_immersive",
        Some(x) => x,
    };
    let eyes = match (yes("HasLeftStereoEyeView") && yes("HasRightStereoEyeView"), word("ViewPackingKind")) {
        (false, _) => "one",
        (true, Some("SideBySide")) => "side_by_side",
        (true, Some("OverUnder")) => "top_bottom",
        (true, _) => "both",
    };
    let sound: Vec<Value> = pn_media::probe(path).map_or(vec![], |i| i.audio.iter().map(|s| json!({"codec": s.codec, "channels": s.channels, "layout": s.layout})).collect());
    let mut o = json!({"path": path, "projection": projection, "eyes": eyes, "sound": sound, "verified": false, "note": UNVERIFIED});
    for (k, n) in [("HeroEye", "hero"), ("StereoCameraBaseline", "baseline_um"), ("HorizontalDisparityAdjustment", "disparity"), ("HorizontalFieldOfView", "field_of_view_mdeg"), ("CameraCalibrationDataLensCollection", "lenses")] {
        if let Some(v) = m.get(k) {
            o[n] = v.clone()
        }
    }
    Ok(o.into())
}
/// What a movie of a timeline would be for a headset, and what is missing for it to be one.
fn to_make(s: &Sequence) -> Value {
    let projection = if s.sphere && s.vr180 { "vr180" } else if s.sphere { "360" } else { "flat" };
    let mut missing: Vec<&str> = vec![];
    if !s.sphere && !s.stereo {
        missing.push("it is a flat timeline of one eye: timeline(op=settings, values: {sphere: true, vr180: true, stereo: true}) makes it one of the half in front, of both eyes")
    }
    let shape = if s.vr180 { s.width == s.height } else { s.width == 2 * s.height };
    if s.sphere && !shape {
        missing.push(if s.vr180 { "a movie of VR180 is as wide as high" } else { "a movie of everything around is twice as wide as high" })
    }
    let both = json!([{"codec": "hevc10", "eyes": "shown", "is": "one picture of each eye (MV-HEVC)"}, {"codec": "hevc10", "eyes": "side_by_side", "is": "both in one picture"}, {"codec": "hevc10", "eyes": "top_bottom", "is": "both in one picture"}]);
    let render = if s.stereo { both } else { json!([{"codec": "hevc10"}]) };
    json!({"timeline": format!("timeline:{}", s.id), "projection": projection, "eyes": if s.stereo { "both" } else { "one" }, "missing": missing, "render_settings": render, "verified": false})
}
