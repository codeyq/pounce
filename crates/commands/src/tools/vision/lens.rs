//! `lens`: the distortion of a lens from the edges of a picture, and profiles of lenses by what files say of themselves.
use super::*;
use pn_engine::library as lib;
use pn_model::{Effect, ParamSet};
use pn_vision::frames::{Want, grab};

pub(super) fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "analyze" => analyze(app, a),
        "save" => save(app, a),
        "apply" => apply(app, a),
        _ => list(a),
    }
}
/// What the edges of some frames of a clip say together.
fn look(s: &Shot, frames: &[i64]) -> Result<pn_vision::lens::Lens> {
    let mut found = vec![];
    for f in frames {
        let p = grab(&s.f.src, *f, &Want::picture(1280, s.f.view()))?.picture.context("no picture")?;
        found.extend(pn_vision::lens::find(&p.luma()));
    }
    ensure!(!found.is_empty(), "there is nothing long and straight in the picture of clip:{} that says how its lens bends: at= a moment with walls, frames or a horizon, or param_set distort by eye", s.clip.id);
    // the one in the middle: a frame that is misled does not count
    found.sort_by(|a, b| a.distort.total_cmp(&b.distort));
    Ok(found.swap_remove(found.len() / 2))
}
fn analyze(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    let mut rows = vec![];
    for id in &clips {
        let s = Shot::open(app, &seq, *id)?;
        let n = s.shows.len();
        let frames = match a.get("at") {
            Some(_) => vec![s.shows[s.index(app, a, "at")?].2],
            None => [n / 6, n / 2, n - 1 - n / 6].map(|i| s.shows[i].2).to_vec(),
        };
        let l = look(&s, &frames)?;
        rows.push((*id, l))
    }
    let (_, info) = app.mutate(a, "Straighten lines", |p| {
        for (id, l) in &rows {
            let (s, c) = (schemas::clip_video(), p.clip_mut(seq.id, *id)?);
            c.video.set_f(s, "distort", round(l.distort, 4) as f32)?;
            // the second term where the edges ask for one, and none of one that was there before
            let e = round(l.edge, 4);
            if e == 0.0 { c.video.reset("distort_edge") } else { c.video.set_f(s, "distort_edge", e as f32)? }
        }
        Ok(())
    })?;
    let out: Vec<Value> = rows
        .iter()
        .map(|(id, l)| json!({"clip": cid(*id), "distort": round(l.distort, 4), "distort_edge": round(l.edge, 4), "edges": l.lines, "bend_before": round(l.before, 5), "bend_after": round(l.after, 5)}))
        .collect();
    Ok(with(info, json!({"clips": out})).into())
}
/// Camera, lens and focal length (mm), as the file of a clip names them.
struct Named {
    camera: String,
    lens: String,
    focal: Option<f64>,
}
fn named(app: &App, c: &Clip) -> Option<Named> {
    let p = app.begun();
    let m = p.media.get(&c.media)?;
    let of = |k: &str| m.info.meta.get(k).map(|x| x.trim().to_string()).unwrap_or_default();
    let camera = format!("{} {}", of("camera.make"), of("camera.model")).trim().to_string();
    let focal = of("focal_length").split_whitespace().next().and_then(|x| x.parse::<f64>().ok()).filter(|x| *x > 0.0);
    Some(Named { camera, lens: of("lens"), focal })
}
fn save(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let id = a.clip("clip", app, &seq)?;
    let c = seq.clip(id).context("clip")?;
    let n = named(app, c).filter(|n| !n.lens.is_empty() || !n.camera.is_empty()).with_context(|| format!("the file of {} '{}' names neither a lens nor a camera: a profile would fit nothing (library op=save, kind=section, section=lens keeps the values)", cid(id), c.name))?;
    let sc = schemas::clip_video();
    let at = c.local_time(c.start);
    let mut v = serde_json::Map::new();
    let d = c.video.f(sc, schemas::cv::DISTORT, at);
    v.insert("distort".into(), json!((d as f64 * 1e4).round() / 1e4));
    let edge = c.video.f(sc, schemas::cv::DISTORT_EDGE, at);
    if edge != 0.0 {
        v.insert("distort_edge".into(), json!((edge as f64 * 1e4).round() / 1e4));
    }
    if let (Some(e), Some(s)) = (c.fx.iter().find(|e| e.enabled && e.kind == "chromatic_correction"), schemas::video_fx("chromatic_correction")) {
        for k in ["red", "blue", "purple", "green", "radius"] {
            if !e.params.is_default(k) {
                v.insert(k.into(), json!((e.params.float(s, k, at) as f64 * 1e4).round() / 1e4));
            }
        }
    }
    ensure!(d != 0.0 || v.len() > 1, "{} '{}' has nothing to keep: no distort, no distort_edge and no chromatic_correction", cid(id), c.name);
    for (k, x) in [("camera", &n.camera), ("lens", &n.lens)] {
        if !x.is_empty() {
            v.insert(k.into(), json!(x));
        }
    }
    if let Some(f) = n.focal {
        v.insert("focal_length".into(), json!(format!("{f} mm")));
    }
    let mut name = if n.lens.is_empty() { n.camera.clone() } else { n.lens.clone() };
    if let Some(f) = n.focal {
        name = format!("{name} {f} mm")
    }
    let name = a.str("name").map_or(name, String::from);
    if a.bool("dry_run") == Some(true) {
        return Ok(json!({"name": name, "values": v}).into());
    }
    let key = super::super::library::edit(|s| s.add("lens", "", &name, v.clone()))?;
    Ok(json!({"key": key, "name": name, "values": v}).into())
}
/// The profile for what a file names.
fn fitting<'a>(all: &'a [lib::Own], n: &Named) -> Option<&'a lib::Own> {
    let text = |o: &lib::Own, k: &str| o.values.get(k).and_then(Value::as_str).unwrap_or("").to_lowercase();
    let (lens, camera) = (n.lens.to_lowercase(), n.camera.to_lowercase());
    let fits = |o: &&lib::Own| {
        let (l, c) = (text(o, "lens"), text(o, "camera"));
        o.kind == "lens" && l == lens && (!l.is_empty() || !c.is_empty()) && (c.is_empty() || camera.is_empty() || c == camera)
    };
    let off = |o: &lib::Own| {
        let f = text(o, "focal_length").split_whitespace().next().and_then(|x| x.parse::<f64>().ok());
        match (f, n.focal) {
            (Some(a), Some(b)) => (a / b).ln().abs(),
            (None, None) => 0.0,
            // of a lens with one focal length it may not be said
            _ => 0.05,
        }
    };
    all.iter().filter(fits).map(|o| (off(o), o)).filter(|x| x.0 <= 0.1).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}
fn apply(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let clips = a.need_clips("clips", app, &seq)?;
    let shelf = lib::shelf();
    let (mut todo, mut without) = (vec![], vec![]);
    for id in &clips {
        let c = seq.clip(*id).context("clip")?;
        let n = named(app, c);
        match n.as_ref().and_then(|n| fitting(&shelf.own, n)) {
            Some(o) => todo.push((*id, o.clone())),
            None => {
                let why = match &n {
                    Some(n) if !n.lens.is_empty() || !n.camera.is_empty() => format!("no profile for {}", [n.camera.clone(), n.lens.clone(), n.focal.map_or(String::new(), |f| format!("{f} mm"))].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")),
                    _ => "its file names no lens".into(),
                };
                without.push(json!({"clip": cid(*id), "why": why}))
            }
        }
    }
    ensure!(!todo.is_empty(), "none of the clips has a profile: {}", without.iter().map(|w| format!("{} ({})", w["clip"].as_str().unwrap_or(""), w["why"].as_str().unwrap_or(""))).collect::<Vec<_>>().join(", "));
    todo.iter().for_each(|x| super::super::library::used(&x.1));
    let (done, info) = app.mutate(a, "Lens profile", |p| {
        let mut done = vec![];
        for (id, o) in &todo {
            let num = |k: &str| o.values.get(k).and_then(Value::as_f64);
            let new = p.new_id();
            let c = p.clip_mut(seq.id, *id)?;
            c.video.reset("distort");
            c.video.set_f(schemas::clip_video(), "distort", num("distort").unwrap_or(0.0) as f32)?;
            // the second term of the profile: one that has none (as those that were kept before there was one) leaves none
            c.video.reset("distort_edge");
            if let Some(e) = num("distort_edge").filter(|e| *e != 0.0) {
                c.video.set_f(schemas::clip_video(), "distort_edge", e as f32)?
            }
            let fringe: Vec<(&str, f64)> = ["red", "blue", "purple", "green", "radius"].into_iter().filter_map(|k| Some((k, num(k)?))).collect();
            if !fringe.is_empty() {
                let s = schemas::video_fx("chromatic_correction").context("effect")?;
                let i = match c.fx.iter().position(|e| e.kind == "chromatic_correction") {
                    Some(i) => i,
                    None => {
                        // what a lens did comes first
                        c.fx.insert(0, Effect::new(new, "chromatic_correction"));
                        0
                    }
                };
                let e = &mut c.fx[i];
                e.params = ParamSet::default();
                schemas::begin(&e.kind, &mut e.params);
                for (k, v) in fringe {
                    e.params.set_f(s, k, v as f32)?
                }
            }
            done.push(json!({"clip": cid(*id), "profile": o.key(), "name": o.name}))
        }
        Ok(done)
    })?;
    Ok(with(info, json!({"applied": done, "without": without})).into())
}
fn list(a: &Args) -> Result<Out> {
    let text = a.str("text").unwrap_or("").to_lowercase();
    let shelf = lib::shelf();
    let rows: Vec<Value> = shelf.own.iter().filter(|o| o.kind == "lens" && (text.is_empty() || o.name.to_lowercase().contains(&text))).map(|o| json!({"key": o.key(), "name": o.name, "values": o.values})).collect();
    Ok(json!({"profiles": rows}).into())
}
