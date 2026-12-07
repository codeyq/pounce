//! HTML graphics as titles (title-html): `title op=add template=<folder or .ograf.json> fields={…} actions=[…]` places an OGraf template (v1) as a
//! clip; `title op=set clips fields actions` changes it. The template goes into the library of graphics (by the SHA-256 of its files); its fields
//! are parameters of the clip (Inspector, keyframes, undo as one step: `param_set target=generator:N`); its actions are when it comes in, goes out
//! and does what else its manifest offers (`customActions`). The helper `pounce-web` draws it (pn_media::web).
use super::*;
use pn_media::web::{self, Action, Template, ograf};
use pn_model::edit as ed;

/// Of a file for others that takes nothing along (a bin, a template of projects): that its graphics draw only where their templates are.
pub(super) fn not_along(p: &Project) {
    let n = pn_engine::carry::along::keys(p).len();
    if n > 0 {
        crate::value::warn(format!("the templates of {n} HTML graphic{} are not in this file: elsewhere they draw nothing. project_package(op=write) takes them along", if n == 1 { "" } else { "s" }))
    }
}
/// The call places a graphic of a template, not a title of Pounce.
pub(super) fn wanted(a: &Args) -> bool {
    matches!(a.op(), "add") && a.str("template").is_some_and(|t| !t.is_empty())
}
/// A template of a call: read from where it lies.
fn template(a: &Args) -> Result<Template> {
    let path = abs_path(a.need("template")?);
    let t = Template::read(&path)?;
    ensure!(t.non_real_time, "{} cannot be stepped frame by frame (its manifest says supportsNonRealTime false), and Pounce draws every frame so: it cannot be placed", t.name);
    Ok(t)
}
/// The value of a field as a parameter takes it: colours as #rrggbb are numbers.
fn value_of(f: &web::Field, v: &Value) -> Result<Value> {
    Ok(match (f.ty, v) {
        (ParamType::Color, Value::String(s)) => json!(ograf::hex(s).with_context(|| format!("{}: a colour is #rrggbb, not '{s}'", f.id))?),
        (ParamType::Str, Value::String(_)) => v.clone(),
        (ParamType::Str, _) => bail!("{}: a text", f.id),
        _ => v.clone(),
    })
}
/// Sets fields of a clip of graphic `t`; unknown ones are refused with the names there are.
fn set_fields(c: &mut Clip, t: &Template, s: &'static ParamSchema, fields: &serde_json::Map<String, Value>) -> Result<()> {
    for (k, v) in fields {
        let f = t.fields.iter().find(|f| f.id == *k && f.id != ograf::ACTIONS).with_context(|| {
            format!("{} has no field '{k}'; it has {}", t.name, if t.fields.is_empty() { "none".to_string() } else { t.fields.iter().map(|f| f.id.as_str()).collect::<Vec<_>>().join(", ") })
        })?;
        if f.ty == ParamType::Str {
            ensure!(v.is_string(), "{k}: a text");
            c.gen_params.set_text(k, v.as_str().unwrap_or(""));
        } else {
            value::set(&mut c.gen_params, s, k, &value_of(f, v)?, None, None).with_context(|| format!("field {k}"))?
        }
    }
    Ok(())
}
/// Actions of a call: checked against the template and the clip's length.
fn actions_of(a: &Args, t: &Template, dur: Time) -> Result<Option<String>> {
    let Some(v) = a.get("actions") else { return Ok(None) };
    let list: Vec<Action> = serde_json::from_value(v.clone()).context("actions are a list of {at: seconds, type: play|stop|update|custom, id?, payload?, data?, step?, skip?}")?;
    t.check(&list, dur.secs())?;
    let mut list = list;
    list.sort_by(|x, y| x.at.total_cmp(&y.at));
    Ok(Some(serde_json::to_string(&list)?))
}
/// What a clip of a graphic is, as get and add say it.
pub(super) fn said(c: &Clip) -> Option<Value> {
    if !c.generator.starts_with(ograf::OGRAF) {
        return None;
    }
    let t = web::installed(&c.generator).ok()?;
    let s = t.register();
    let at = c.key_origin;
    let fields: serde_json::Map<String, Value> = t
        .fields
        .iter()
        .filter(|f| f.id != ograf::ACTIONS)
        .map(|f| (f.id.clone(), f.json(c.gen_params.value(s, &f.id, at), (f.ty == ParamType::Str).then(|| c.gen_params.text(&f.id)))))
        .collect();
    let text = c.gen_params.text(ograf::ACTIONS);
    let actions = if text.trim().is_empty() { t.usual(c.dur.secs() * 1000.0) } else { Action::parse(text).unwrap_or_default() };
    let custom: Vec<Value> = t.custom_actions().into_iter().map(|(id, name)| json!({"id": id, "name": name})).collect();
    Some(json!({"template": t.name, "key": t.key, "fields": fields, "actions": actions, "usual_actions": text.trim().is_empty(), "custom_actions": custom}))
}
/// What titles of Pounce take and a graphic of a template does not.
fn not_ours(a: &Args) -> Result<()> {
    for k in ["text", "preset", "values", "runs", "type"] {
        ensure!(a.get(k).is_none(), "{k} is of titles of Pounce; a graphic of a template has fields and actions");
    }
    Ok(())
}
pub(super) fn add(app: &App, a: &Args) -> Result<Out> {
    not_ours(a)?;
    let seq = app.seq(a)?;
    let t = template(a)?;
    ensure!(web::available(), "this Pounce has no helper for HTML (pounce-web beside it): graphics cannot be drawn");
    let key = web::install(&t)?;
    let s = t.register();
    let at = a.time("at", app, &seq)?;
    let dur = a.dur("dur", seq.rate)?.unwrap_or(Time::SECOND * 5);
    let track = a.track("track", &seq)?;
    let fields = match a.get("fields") {
        None => serde_json::Map::new(),
        Some(v) => v.as_object().cloned().context("fields: an object of the template's fields")?,
    };
    let actions = actions_of(a, &t, dur)?;
    let (r, info) = app.mutate(a, "Title", |p| {
        let spec = ed::SourceSpec { kind: ClipKind::Generator, generator: key.clone(), src_in: Some(Time::ZERO), src_out: Some(dur), ..Default::default() };
        let mode = if track.is_some() { ed::PlaceMode::Overwrite } else { ed::PlaceMode::PlaceOnTop };
        let r = ed::place(p, seq.id, &spec, mode, at.unwrap_or(app.playhead(&seq)), track, None, None)?;
        for i in &r.video {
            let c = p.clip_mut(seq.id, *i)?;
            c.name = t.name.clone();
            // (texts that are not given are the template's: nothing is written of them, so that they are no change of the person's)
            set_fields(c, &t, s, &fields)?;
            if let Some(x) = &actions {
                c.gen_params.set_text(ograf::ACTIONS, x)
            }
        }
        let clip = r.video.first().and_then(|i| p.seq(seq.id)?.clip(*i).cloned());
        Ok(json!({"clip": r.video.first().map(|i| cid(*i)), "start": time_json(&seq, r.start), "end": time_json(&seq, r.end), "graphic": clip.as_deref().and_then(said)}))
    })?;
    Ok(with(info, r).into())
}
/// `title op=set` of clips of graphics: fields and actions (the rest of a title's arguments are not theirs).
pub(super) fn set(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let list = a.need_clips("clips", app, &seq)?;
    not_ours(a)?;
    let fields = match a.get("fields") {
        None => serde_json::Map::new(),
        Some(v) => v.as_object().cloned().context("fields: an object of the template's fields")?,
    };
    ensure!(!fields.is_empty() || a.get("actions").is_some(), "give fields or actions");
    let (r, info) = app.mutate(a, "Title", |p| {
        for i in &list {
            let c = p.clip_mut(seq.id, *i)?;
            ensure!(c.generator.starts_with(ograf::OGRAF), "clip:{} is no graphic of a template", c.id);
            let t = web::installed(&c.generator)?;
            let s = t.register();
            set_fields(c, &t, s, &fields)?;
            if let Some(x) = actions_of(a, &t, c.dur)? {
                c.gen_params.set_text(ograf::ACTIONS, &x)
            }
        }
        let s = p.seq(seq.id).context("no timeline")?;
        Ok(json!({"graphics": list.iter().filter_map(|i| s.clip(*i)).map(|c| json!({"clip": cid(c.id), "graphic": said(c)})).collect::<Vec<_>>()}))
    })?;
    Ok(with(info, r).into())
}
/// `title op=get` of clips that are all graphics of templates: what each is. None: they are titles of Pounce (or not all graphics).
pub(super) fn get(app: &App, a: &Args) -> Option<Result<Out>> {
    a.get("clips")?;
    let seq = app.seq(a).ok()?;
    let list = a.need_clips("clips", app, &seq).ok()?;
    let all = !list.is_empty() && list.iter().all(|i| seq.clip(*i).is_some_and(|c| c.generator.starts_with(ograf::OGRAF)));
    all.then(|| {
        let v: Vec<Value> = list.iter().filter_map(|i| seq.clip(*i)).map(|c| json!({"clip": cid(c.id), "start": time_json(&seq, c.start), "duration_s": c.dur.secs(), "graphic": said(c)})).collect();
        Ok(json!({"titles": v}).into())
    })
}
