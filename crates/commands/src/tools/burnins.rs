//! Burn-ins of a project and of its clips (`pn_model::burns`): what renders write over pictures when they take them (`burn_project`). In the title tool,
//! beside the watermark of a timeline.
use super::*;
use pn_model::burns::{self, Burn};

pub(super) fn burnin(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a).ok();
    let of_clips = a.get("clips").is_some();
    let clips: Vec<Id> = match &seq {
        Some(s) if of_clips => {
            let all = a.clips("clips", app, s)?;
            let seen: Vec<Id> = all.iter().copied().filter(|c| s.find(*c).is_some_and(|f| f.0.kind != TrackKind::Audio)).collect();
            ensure!(!seen.is_empty() || all.is_empty(), "sound has no picture that something could be written over");
            seen
        }
        _ if of_clips => bail!("there is no timeline yet"),
        _ => vec![],
    };
    ensure!(!of_clips || !clips.is_empty(), "no clip is meant");
    let (clear, preset) = (a.bool("reset") == Some(true), a.str("preset"));
    let given = a.get("values").map(|v| v.as_object().context("values is an object: {\"bottom_left\": \"{clip}\"}; null takes one away")).transpose()?;
    if given.is_none() && preset.is_none() && !clear {
        return Ok(told(&app.project(), seq.as_deref(), &clips).into());
    }
    // what is put in, and what is taken out
    let mut put: Vec<(&'static str, Option<String>)> = vec![];
    if let Some(p) = preset {
        super::presets::used(p);
        let x = pn_engine::job::preset_params(p).with_context(|| format!("unknown preset '{p}'. Presets: {}", pn_engine::job::preset_ids().join(", ")))?;
        let view = x.to_view(schemas::job(), None);
        for n in burns::NAMES {
            if x.find(n).is_some()
                && let Some(v) = view.get(n)
            {
                put.push((n, Some(burns::check(n, v)?.1)))
            }
        }
        ensure!(!put.is_empty(), "the preset '{p}' has no burn-ins");
    }
    for (k, v) in given.into_iter().flatten() {
        put.push(match v {
            Value::Null => (burns::name(k).with_context(|| format!("'{k}' is no burn-in. Valid: {}", burns::NAMES.join(", ")))?, None),
            v => {
                let (n, t) = burns::check(k, v)?;
                (n, Some(t))
            }
        })
    }
    let set = |b: &mut Burn| {
        if clear {
            b.clear()
        }
        for (k, v) in &put {
            match v {
                Some(v) => drop(b.insert((*k).into(), v.clone())),
                None => drop(b.remove(*k)),
            }
        }
    };
    let label = if of_clips { "Burn-ins of clips" } else { "Burn-ins of the project" };
    let (_, info) = app.mutate(a, label, |p| {
        if of_clips {
            let sid = seq.as_ref().context("no timeline")?.id;
            clips.iter().try_for_each(|c| {
                set(&mut p.clip_mut(sid, *c)?.burn);
                Ok(())
            })
        } else {
            set(&mut p.burn);
            Ok(())
        }
    })?;
    let now = app.project();
    let mut wrong: Vec<String> = pn_engine::burnin::problems_of(&now.burn, &now);
    if let Some(s) = seq.as_ref().and_then(|s| now.seq(s.id)) {
        wrong.extend(clips.iter().filter_map(|c| s.clip(*c)).flat_map(|c| pn_engine::burnin::problems_of(&c.burn, &now)));
    }
    wrong.dedup();
    wrong.into_iter().for_each(crate::value::warn);
    Ok(with(info, told(&now, seq.as_ref().and_then(|s| now.seq(s.id)).map(|s| &**s), &clips)).into())
}
fn told(p: &Project, s: Option<&Sequence>, clips: &[Id]) -> Value {
    let mut o = json!({"project": p.burn, "words": pn_engine::burnin::TOKENS, "note": "renders write it over their pictures with burn_project=true (render settings); what a render says itself goes before a clip's, that before the project's, and an empty text keeps a place free"});
    let own: Vec<Value> = s
        .into_iter()
        .flat_map(|s| s.video.iter().flat_map(|t| &t.clips))
        .filter(|c| if clips.is_empty() { !c.burn.is_empty() } else { clips.contains(&c.id) })
        .map(|c| json!({"clip": cid(c.id), "burn": c.burn}))
        .collect();
    if !own.is_empty() {
        o["clips"] = json!(own)
    }
    o
}
