//! Texts and colours of an animation (Lottie) that a clip has others of (title-lottie): `title op=slots | override`. They are of the clip (`Reading::over`): two clips of one
//! animation say two things.
use super::*;

pub(super) const OPS: [&str; 2] = ["slots", "override"];
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let ids = a.need_clips("clips", app, &seq)?;
    let of = |id: Id| -> Result<(ClipRef, Vec<Slot>)> {
        let c = seq.clip(id).cloned().with_context(|| format!("no clip:{id}"))?;
        let slots = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media).map(|m| m.info.slots()).unwrap_or_default();
        ensure!(!slots.is_empty(), "clip:{id} is no animation with texts or colours of its own");
        Ok((c, slots))
    };
    if a.op() == "slots" {
        let list: Vec<Value> = ids
            .iter()
            .map(|id| {
                let (c, slots) = of(*id)?;
                let one = |s: &Slot| {
                    let mut o = json!({"id": s.id, "name": s.name, "kind": s.kind, "value": s.value});
                    if let Some(v) = c.input.over.get(&s.id) {
                        o["override"] = json!(v)
                    }
                    o
                };
                let left = p.media.get(&c.media).and_then(|m| m.info.meta.get("lottie.left_out").cloned());
                let mut o = json!({"clip": cid(*id), "slots": slots.iter().map(one).collect::<Vec<_>>()});
                if let Some(l) = left {
                    o["not_drawn"] = json!(l.split(", ").collect::<Vec<_>>())
                }
                Ok(o)
            })
            .collect::<Result<_>>()?;
        return Ok(json!({"clips": list}).into());
    }
    let vals = a.get("values").and_then(Value::as_object).context("values: {\"text:Title\": \"Hello\", \"color:Logo/Fill\": \"#ff8000\"}; null takes one away")?;
    ensure!(!vals.is_empty(), "values is empty");
    let mut new = vec![];
    for id in &ids {
        let (c, slots) = of(*id)?;
        let mut over = c.input.over.clone();
        for (k, v) in vals {
            // by its id, or by a name that is one slot's alone
            let named: Vec<&Slot> = slots.iter().filter(|s| s.id == *k).chain(slots.iter().filter(|s| s.id != *k && s.name == *k)).collect();
            let s = match named[..] {
                [s] => s,
                [s, ..] if s.id == *k => s,
                [] => bail!("the animation of clip:{id} has no '{k}'; it has {}", slots.iter().take(40).map(|s| s.id.as_str()).collect::<Vec<_>>().join(", ")),
                _ => bail!("several of clip:{id} are called '{k}': {}", named.iter().map(|s| s.id.as_str()).collect::<Vec<_>>().join(", ")),
            };
            match v {
                Value::Null => drop(over.remove(&s.id)),
                v if s.kind == "color" => {
                    let d = schemas::title().def("color").context("color")?;
                    let c = pn_model::params::parse_value(d, v).map_err(|e| anyhow!("{k}: {}", e.to_string().trim_start_matches("color: ")))?;
                    let b = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                    over.insert(s.id.clone(), format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2])));
                }
                Value::String(t) => {
                    ensure!(t.len() <= 4000, "{k}: a text has at most 4000 characters");
                    over.insert(s.id.clone(), t.clone());
                }
                v => bail!("{k} is a text, not {v}"),
            }
            // (what the file says itself is no override)
            if over.get(&s.id) == Some(&s.value) {
                over.remove(&s.id);
            }
        }
        new.push((*id, over))
    }
    let ((), info) = app.mutate(a, "Animation texts and colours", |p| {
        for (id, over) in &new {
            p.clip_mut(seq.id, *id)?.input.over = over.clone()
        }
        Ok(())
    })?;
    Ok(with(info, json!({"clips": new.iter().map(|(id, o)| json!({"clip": cid(*id), "overrides": o})).collect::<Vec<_>>()})).into())
}
