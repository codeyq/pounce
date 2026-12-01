use super::*;

pub(super) fn tool() -> D {
    D { name: "flag", title: "Flags", zh: "旗标", core: false, ro: false, destr: false, idem: true, ops: &["add", "remove", "set", "clear", "list"],
        desc: "Flags are colours, as many as wanted per item, besides its one label colour. Media carry their own; a clip shows those of its media and its own. op=add(colors, clips | ids) ; remove(colors, clips | ids) ; set(colors, clips | ids) exactly these ; clear(clips | ids) ; list(timeline?) everything that is flagged, by colour. ids: media:7 ; clips: ids or selectors. Find them: the selector flag:pink (own or of the media; flag:any, \"not flag:any\"), the pool search flag:pink. Colours: those of labels (orange … chocolate).",
        schema: || obj(json!({"clips": clips_s(), "ids": strs("media ids"), "colors": strs("Colours: pink, green ..."), "timeline": tl_s()})), run }
}
fn color(s: &str) -> Result<LabelColor> {
    let c: LabelColor = serde_json::from_value(json!(s.trim().to_ascii_lowercase())).map_err(|e| anyhow!("unknown colour '{s}': {e}"))?;
    ensure!(c != LabelColor::None, "'none' is no flag; op=clear takes them away");
    Ok(c)
}
/// `flag:<color>` and `flag:any` of the selectors.
pub(crate) fn matches(p: &Project, c: &Clip, word: &str) -> Result<bool> {
    let f = p.flags_seen(c);
    Ok(if matches!(word, "any" | "yes") { !f.is_empty() } else { f.contains(&color(word)?) })
}
fn words(v: &[LabelColor]) -> Vec<Value> {
    v.iter().map(|c| json!(c)).collect()
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    if a.op() == "list" {
        let only = a.get("timeline").map(|_| app.seq(a)).transpose()?.map(|s| s.id);
        let mut rows: std::collections::BTreeMap<u8, (LabelColor, Vec<Value>, Vec<Value>)> = Default::default();
        for m in p.media.values() {
            for f in &m.flags {
                rows.entry(*f as u8).or_insert((*f, vec![], vec![])).1.push(json!(mid(m.id)))
            }
        }
        for s in p.sequences.values().filter(|s| only.is_none_or(|o| o == s.id)) {
            for c in s.tracks().flat_map(|t| &t.clips) {
                for f in &c.flags {
                    rows.entry(*f as u8).or_insert((*f, vec![], vec![])).2.push(json!(cid(c.id)))
                }
            }
        }
        return Ok(json!({"flags": rows.into_values().map(|(f, m, c)| json!({"color": f, "media": m, "clips": c})).collect::<Vec<_>>()}).into());
    }
    let colors = a.strings("colors").iter().map(|s| color(s)).collect::<Result<Vec<_>>>()?;
    ensure!(!colors.is_empty() || a.op() == "clear", "'colors' is required: [\"pink\"]");
    let op = a.op();
    let change = |v: &mut Vec<LabelColor>| {
        *v = match op {
            "add" => pn_model::flags_of(v.iter().copied().chain(colors.iter().copied())),
            "remove" => v.iter().copied().filter(|c| !colors.contains(c)).collect(),
            "set" => pn_model::flags_of(colors.iter().copied()),
            _ => vec![],
        }
    };
    let ids: Vec<Id> = a.ids("ids", "media")?;
    let seq = if a.get("clips").is_some() { Some(app.seq(a)?) } else { None };
    let clips = match &seq {
        Some(s) => a.need_clips("clips", app, s)?,
        None => vec![],
    };
    ensure!(!ids.is_empty() || !clips.is_empty(), "name clips (clips) or media (ids)");
    let (r, info) = app.mutate(a, "Flags", |p| {
        let mut out = vec![];
        for i in &ids {
            let m = p.media_mut(*i)?;
            change(&mut m.flags);
            out.push(json!({"id": mid(*i), "flags": words(&m.flags)}))
        }
        for i in &clips {
            let c = p.clip_mut(seq.as_ref().map_or(0, |s| s.id), *i)?;
            change(&mut c.flags);
            out.push(json!({"id": cid(*i), "flags": words(&c.flags)}))
        }
        Ok(out)
    })?;
    Ok(with(info, json!({"items": r})).into())
}
