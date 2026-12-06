//! Deliverables of one timeline (cm-trims): targets, and what clips and timelines have for them.
use super::*;
use params::Target as Addr;
use pn_model::trims::{self as tr, Target, Trim};

const OF_TARGET: [&str; 5] = ["output", "peak_nits", "paper_white", "gamut_limit", "drt"];
fn names(p: &Project) -> String {
    if p.targets.is_empty() { "there is none yet: color_manage op=trim, target, values: {output, peak_nits} makes one".into() } else { format!("targets: {}", p.targets.iter().map(|t| t.name.clone()).collect::<Vec<_>>().join(", ")) }
}
/// Nothing, or a target of the project.
pub(super) fn known(p: &Project, name: &str) -> Result<()> {
    ensure!(name.is_empty() || p.target(name).is_some(), "there is no target '{name}'; {}", names(p));
    Ok(())
}
pub(super) fn is_one(p: &Project, name: &str) -> Result<()> {
    ensure!(!name.is_empty(), "which target? The timeline is seen for none; {}", names(p));
    known(p, name)
}
/// The parameters of a trim; those that are as they are by themselves are not kept.
pub(super) fn with<R>(p: &mut Project, sid: Id, id: Id, target: &str, mut f: impl FnMut(&mut ParamSet, &'static ParamSchema) -> Result<R>) -> Result<Vec<R>> {
    is_one(p, target)?;
    let clean = |t: &mut Trim| {
        tr::clean(&mut t.params, schemas::node());
        tr::clean(&mut t.sizing, schemas::output_sizing())
    };
    if id == sid {
        return tr::change(&mut p.seq_mut(sid)?.trims, target, |t| {
            let r = vec![f(&mut t.sizing, schemas::output_sizing())?, f(&mut t.params, schemas::node())?];
            clean(t);
            Ok(r)
        });
    }
    if let Some(s) = p.seq(sid)
        && let Some((t, ..)) = s.find(id)
    {
        ensure!(t.kind == TrackKind::Video, "clip:{id} is no picture: trims are of pictures");
        ensure!(!t.locked, "track {} is locked: unlock it to edit it", s.track_label(t.id));
    }
    tr::change(&mut p.clip_mut(sid, id)?.trims, target, |t| {
        let r = vec![f(&mut t.params, schemas::node())?];
        clean(t);
        Ok(r)
    })
}
fn told(p: &Project, t: &Target) -> Value {
    let n: usize = p.sequences.values().flat_map(|s| s.video.iter().flat_map(|k| &k.clips)).filter(|c| tr::of(&c.trims, &t.name).is_some()).count();
    let whole: Vec<String> = p.sequences.values().filter(|s| tr::of(&s.trims, &t.name).is_some()).map(|s| format!("timeline:{}", s.id)).collect();
    let seen: Vec<String> = p.sequences.values().filter(|s| s.target == t.name).map(|s| format!("timeline:{}", s.id)).collect();
    json!({"target": t.name, "output": t.output, "peak_nits": t.peak_nits, "paper_white": t.paper_white, "gamut_limit": t.gamut_limit, "drt": t.drt, "clips": n, "timelines": whole, "seen_by": seen})
}
fn all(p: &Project) -> Value {
    p.targets.iter().map(|t| told(p, t)).collect()
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let Some(name) = a.str("target").map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) else {
        // nothing is seen for a target any more
        if a.bool("show") == Some(false) {
            let s = app.seq(a)?;
            let (_, info) = app.mutate(a, "Show no target", |q| {
                q.seq_mut(s.id)?.target.clear();
                Ok(())
            })?;
            return Ok(with_(info, json!({"targets": all(&app.project()), "shown": ""})).into());
        }
        ensure!(a.get("values").is_none() && a.get("clips").is_none() && a.bool("remove") != Some(true), "trim: which target? {}", names(&p));
        let shown = app.seq(a).map(|s| s.target.clone()).unwrap_or_default();
        return Ok(json!({"targets": all(&p), "shown": shown}).into());
    };
    ensure!(name.chars().count() <= 40 && !name.contains('/') && !name.chars().any(char::is_control), "trim: a name of at most 40 characters without /");
    let remove = a.bool("remove") == Some(true);
    let whole = a.bool("whole") == Some(true);
    let vals = a.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
    ensure!(!(whole && a.get("clips").is_some()), "trim: clips, or whole=true for the timeline: not both");
    let of_clips = a.get("clips").is_some();
    if remove && !whole && !of_clips {
        is_one(&p, &name)?;
        ensure!(vals.is_empty(), "trim: remove=true takes no values");
        let (_, info) = app.mutate(a, &format!("Remove target {name}"), |q| {
            q.drop_target(&name);
            Ok(())
        })?;
        return Ok(with_(info, json!({"removed": name, "targets": all(&app.project())})).into());
    }
    let seq = if whole || of_clips || a.get("show").is_some() { Some(app.seq(a)?) } else { None };
    let clips = match (&seq, of_clips) {
        (Some(s), true) => crate::applies::pictures(s, a.need_clips("clips", app, s)?)?,
        _ => vec![],
    };
    if whole || of_clips {
        is_one(&p, &name)?;
        ensure!(remove || !vals.is_empty(), "trim: values say what the {} for {name}; remove=true takes it away", if whole { "timeline has" } else { "clips have" });
    } else {
        ensure!(!vals.is_empty() || p.target(&name).is_some(), "there is no target '{name}'; {}", names(&p));
        if vals.is_empty() && a.get("show").is_none() {
            return Ok(json!({"target": p.target(&name).map(|t| told(&p, t))}).into());
        }
    }
    let label = match () {
        _ if whole || of_clips => format!("Trim for {name}"),
        _ if vals.is_empty() && a.get("show").is_some() => format!("Show {name}"),
        _ => format!("Target {name}"),
    };
    let show = a.bool("show");
    let (_, info) = app.mutate(a, &label, |q| {
        if !whole && !of_clips {
            target(q, &name, &vals)?
        }
        if let Some(s) = &seq {
            let owners: Vec<Id> = if whole { vec![s.id] } else { clips.clone() };
            for id in owners {
                if remove {
                    if id == s.id { q.seq_mut(id)?.trims.retain(|t| t.target != name) } else { q.clip_mut(s.id, id)?.trims.retain(|t| t.target != name) }
                    continue;
                }
                let mut hit: Vec<&str> = vec![];
                with(q, s.id, id, &name, |ps, sc| {
                    for (k, v) in &vals {
                        // (of a timeline the sizing is that of its output)
                        let base = k.split('.').next().unwrap_or(k);
                        if sc.def(base).is_none() || hit.contains(&k.as_str()) {
                            continue;
                        }
                        hit.push(k);
                        if v.is_null() { ps.reset(base) } else { crate::value::set(ps, sc, k, &crate::value::kept_of(sc, k, v), None, Some(s))? }
                    }
                    Ok(())
                })?;
                if let Some(k) = vals.keys().find(|k| !hit.contains(&k.as_str())) {
                    bail!("{}", params::unknown(s, &if id == s.id { Addr::Trim(id, name.clone()) } else { Addr::Node(id, 0) }, k))
                }
            }
            if let Some(on) = show {
                let t = q.seq_mut(s.id)?;
                if on { t.target = name.clone() } else if t.target == name { t.target.clear() }
            }
        }
        Ok(())
    })?;
    let p = app.project();
    let shown = seq.as_ref().and_then(|s| p.seq(s.id)).map(|s| s.target.clone());
    Ok(with_(info, json!({"target": p.target(&name).map(|t| told(&p, t)), "shown": shown, "clips": clips.iter().map(|c| cid(*c)).collect::<Vec<_>>()})).into())
}
/// Makes a target, or changes one.
fn target(p: &mut Project, name: &str, vals: &serde_json::Map<String, Value>) -> Result<()> {
    let at = p.targets.iter().position(|t| t.name == name);
    let mut t = match at {
        Some(i) => p.targets[i].clone(),
        None => {
            ensure!(p.targets.len() < tr::MOST, "a project has at most {} targets", tr::MOST);
            // what a new one is made for has to be said
            Target { name: name.into(), output: String::new(), ..Default::default() }
        }
    };
    for (k, v) in vals {
        let text = || v.as_str().with_context(|| format!("{k}: a word, not {v}"));
        let nits = |lo: f64, hi: f64| -> Result<Option<f32>> {
            if v.is_null() {
                return Ok(None);
            }
            let x = v.as_f64().filter(|x| x.is_finite()).with_context(|| format!("{k}: a number, not {v}"))?;
            ensure!((lo..=hi).contains(&x), "{k} {x} is not from {lo} to {hi} cd/m²");
            Ok(Some(x as f32))
        };
        match k.as_str() {
            "output" => {
                let id = text()?;
                let d = pn_color::find_space(id).with_context(|| format!("unknown color space '{id}'"))?;
                if t.peak_nits.is_none() && !vals.contains_key("peak_nits") {
                    // the light that such a display is taken for
                    t.peak_nits = Some(pn_render::display_peak(&ColorSettings { output: d.id.into(), peak_nits: if pn_color::drt::is_hdr(d.space) { 1000.0 } else { 100.0 }, ..p.color.clone() }, d.space, None))
                }
                t.output = d.id.into()
            }
            "peak_nits" => t.peak_nits = nits(1.0, 10_000.0)?,
            "paper_white" => t.paper_white = nits(1.0, 1000.0)?,
            "gamut_limit" => {
                let g = if v.is_null() { "" } else { text()? };
                ensure!(matches!(g, "" | "none" | "p3" | "rec709"), "gamut_limit: '' (the project's), none, p3 or rec709, not '{g}'");
                t.gamut_limit = g.into()
            }
            "drt" => {
                let d = if v.is_null() { "" } else { text()? };
                ensure!(d.is_empty() || pn_model::colour_ids::DRTS.contains(&d), "drt: one of {}", pn_model::colour_ids::DRTS.join(", "));
                t.drt = d.into()
            }
            _ => bail!("targets have no setting '{k}': {}", OF_TARGET.join(", ")),
        }
    }
    ensure!(!t.output.is_empty(), "a target says what it is made for: values: {{output: rec709 | pq | hlg | ..., peak_nits}}; {}", names(p));
    match at {
        Some(i) => p.targets[i] = t,
        None => p.targets.push(t),
    }
    Ok(())
}
fn with_(a: Value, b: Value) -> Value {
    super::with(a, b)
}
