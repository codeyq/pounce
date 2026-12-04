//! `immersive`: pictures of everything around (360), and of two eyes (spatial video).
use super::view;
use super::*;
use pn_model::schemas::SPHERE;
use pn_render::{Plan, RenderOpts};

pub(super) fn tools() -> Vec<ToolDef> {
    vec![D { name: "immersive", title: "Immersive video", zh: "沉浸式视频", core: false, ro: false, destr: false, idem: true, ops: &["view", "viewer", "reframe", "turn", "place", "off", "stereo", "get"],
        desc: "360 video (equirectangular) and spatial video (both eyes). op=view(at?, yaw, pitch, fov, eye?, width?) shows what a 360 timeline has in a direction, as a flat picture, and changes nothing; of a spatial timeline the eye left, right, both (beside each other), anaglyph or difference ; viewer(on, yaw, pitch, fov, eye: left|right|off) turns that of the app to there, or back to everything around ; reframe(clips, yaw, pitch, roll, fov, at?) makes 360 clips a flat view (degrees: to the right, up, clockwise, how wide); with at (a time) the values are keys there, so that the view moves ; turn(clips, yaw, pitch, roll, at?) turns everything around in a 360 timeline ; place(clips, yaw, pitch, roll, fov, at?) puts flat clips, titles and pictures into a 360 timeline in a direction, as wide as fov ; off(clips) pictures again ; stereo(clips, convergence, swap, at?) both eyes of spatial clips together: convergence in % of the width (positive: nearer), swap ; get(clips). A timeline is 360 or has both eyes by timeline(op=settings, values: {sphere: true} or {stereo: true}); renders of it say so in the file. What a file is, when it does not say it: media_set values.projection (equirect, half_equirect, flat).",
        schema: || obj(json!({"clips": clips_s(), "at": time_s(), "yaw": num("Degrees to the right."), "pitch": num("Degrees up."), "roll": num("Degrees clockwise."), "fov": num("Width of the view or of what is placed, 5..170 degrees."), "eye": en(&["left", "right", "both", "anaglyph", "difference", "off"], "view: what is shown of a timeline with both eyes; viewer: left, right, off."), "on": boolean("viewer: false shows everything around again."), "width": int("view: pixels (default 1280)."), "format": en(&["jpeg", "png"], "view: of the picture."), "convergence": num("stereo: % of the width, -10..10."), "swap": boolean("stereo: the eyes change places."), "timeline": tl_s()})), run }.into()]
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    if a.op() == "view" {
        return view(app, a, &seq);
    }
    if a.op() == "viewer" {
        return look(app, a, &seq);
    }
    let clips = a.need_clips("clips", app, &seq)?;
    let p = app.project();
    let of = |id: &Id| -> Result<ClipRef> { seq.clip(*id).cloned().with_context(|| format!("clip:{id} is not in this timeline")) };
    if a.op() == "get" {
        let v: Vec<Value> = clips.iter().map(|id| Ok(told(&p, &*of(id)?))).collect::<Result<_>>()?;
        return Ok(json!({"timeline": format!("timeline:{}", seq.id), "sphere": seq.sphere, "stereo": seq.stereo, "clips": v}).into());
    }
    let mut set: Vec<(&str, Value)> = vec![];
    let args: &[(&str, &str)] = match a.op() {
        "stereo" => &[("convergence", "convergence"), ("swap", "swap_eyes")],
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
            "stereo" => ensure!(m.is_some_and(|m| m.both_eyes(c.stream)), "clip:{id} '{}' has one picture, not one of each eye", c.name),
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
        Some("left") => 1,
        Some("right") => 2,
        Some(e) => bail!("eye: the viewer shows left, right or off, not {e} (op=view makes a picture of it)"),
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
    Ok(json!({"on": on && seq.sphere, "yaw": to[0], "pitch": to[1], "fov": to[2], "eye": (["off", "left", "right"][eye as usize])}).into())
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
    let o = RenderOpts { look: seq.sphere.then_some([yaw as f32, pitch as f32, fov as f32]), ..view::opts(a, w, h) };
    let one = |eye: u8| app.engine.picture(&Plan::build(&app.project(), seq, seq.rate.snap_down(t), &RenderOpts { eye, ..o.clone() }));
    let mut pic = one(match eye {
        Some("right") => 2,
        Some(_) => 1,
        None => 0,
    })?;
    if let Some(how @ ("both" | "anaglyph" | "difference")) = eye {
        let other = one(2)?;
        let (l, r) = (&pic.image, &other.image);
        let px: Vec<[f32; 4]> = match how {
            "both" => (0..h as usize).flat_map(|y| [l, r].map(|i| i.px[y * w as usize..(y + 1) * w as usize].to_vec()).concat()).collect(),
            "anaglyph" => l.px.iter().zip(&r.px).map(|(a, b)| [a[0], b[1], b[2], 1.0]).collect(),
            _ => l.px.iter().zip(&r.px).map(|(a, b)| { let d = |k: usize| (0.5 + (a[k] - b[k]) * 0.5).clamp(0.0, 1.0); [d(0), d(1), d(2), 1.0] }).collect(),
        };
        pic.image = pn_media::Image { w: if how == "both" { w * 2 } else { w }, h, px, color_space: l.color_space.clone() };
    }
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
