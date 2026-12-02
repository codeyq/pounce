//! Words that stand for something, in names and titles: what there is, what it says, names for many things at once.
use super::*;
use pn_engine::variables::{MODIFIERS, Scope, WORDS, expand, is_word, words};
use std::collections::BTreeMap;

pub(super) fn tools() -> Vec<ToolDef> {
    vec![
        D { name: "variables", title: "Words and batch names", zh: "变量与批量命名", core: false, ro: false, destr: false, idem: false, ops: &["list", "expand", "set", "rename", "titles", "fields"],
            desc: "Words in braces that stand for something: {clip} {scene} {take} {tc} {index:3} {client}, with {clip|upper} {scene|or:none} {timeline|file}. op=list(clip?) every word, what it needs and what it says ; expand(template, clips | ids) what a template gives ; set(name, value) a word of one's own for the project ('' removes it), also in render file names ; rename(template, clips | ids media, start?=1) names many things at once, in timeline order (dry_run=true shows the names first) ; titles(template, clips) writes it into titles ; fields(ids, values: {scene, shot, take, camera, reel, any word}) what people write about takes ('' removes).",
            schema: || obj(json!({"template": st("Text with words in braces."), "clips": clips_s(), "ids": strs("media ids"), "clip": st("clip id"), "name": st("Word."), "value": st("What it stands for."), "values": free("Fields."), "start": int("First number of {index}."), "timeline": tl_s()})), run }.into(),
    ]
}
fn now() -> u64 {
    crate::versions::unix_now()
}
fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let seq = app.seq(a).ok();
    // what the template is filled for, in order
    let clips = || -> Result<Vec<ClipRef>> {
        let q = seq.as_ref().context("no timeline")?;
        let ids = a.clips("clips", app, q)?;
        let mut v: Vec<(Time, usize, ClipRef)> = q.tracks().enumerate().flat_map(|(i, t)| t.clips.iter().map(move |c| (c.start, i, c.clone()))).filter(|x| ids.contains(&x.2.id)).collect();
        v.sort_by_key(|x| (x.0, x.1));
        Ok(v.into_iter().map(|x| x.2).collect())
    };
    Ok(match a.op() {
        "list" => {
            let clip = a.opt_id("clip")?.map(|id| seq.as_ref().and_then(|q| q.clip(id).cloned()).with_context(|| format!("no clip:{id}"))).transpose()?;
            let s = Scope { project: Some(&p), timeline: seq.as_deref(), clip: clip.as_deref(), index: 1, count: 1, now: now(), ..Default::default() };
            let says = |w: &str| expand(&format!("{{{w}}}"), &s).ok();
            let list: Vec<Value> = words(&s)
                .iter()
                .map(|w| {
                    let k = WORDS.iter().find(|x| x.0 == *w);
                    json!({"word": format!("{{{w}}}"), "about": k.map_or("a word of one's own", |k| k.2), "needs": k.map_or("", |k| k.1), "says": says(w)})
                })
                .collect();
            json!({"words": list, "modifiers": MODIFIERS.iter().map(|m| json!({"modifier": m.0, "about": m.1})).collect::<Vec<_>>(), "own": p.vars})
        }
        "expand" => {
            let t = a.need("template")?;
            let mut out = vec![];
            if a.get("clips").is_some() {
                let v = clips()?;
                for (i, c) in v.iter().enumerate() {
                    let s = Scope { project: Some(&p), timeline: seq.as_deref(), clip: Some(c), index: a.i64("start").unwrap_or(1) + i as i64, count: v.len() as i64, now: now(), ..Default::default() };
                    out.push(json!({"id": cid(c.id), "text": expand(t, &s)?}));
                }
            } else if a.get("ids").is_some() {
                let ids: Vec<Id> = a.ids("ids", "media")?;
                for (i, id) in ids.iter().enumerate() {
                    let m = p.media.get(id).with_context(|| format!("no media:{id}"))?;
                    let s = Scope { project: Some(&p), timeline: seq.as_deref(), media: Some(m), index: a.i64("start").unwrap_or(1) + i as i64, count: ids.len() as i64, now: now(), ..Default::default() };
                    out.push(json!({"id": mid(*id), "text": expand(t, &s)?}));
                }
            } else {
                let s = Scope { project: Some(&p), timeline: seq.as_deref(), index: 1, count: 1, now: now(), ..Default::default() };
                out.push(json!({"text": expand(t, &s)?}));
            }
            json!({"texts": out})
        }
        "set" => {
            let (n, v) = (a.need("name")?.trim().to_string(), a.need("value")?.to_string());
            ensure!(is_word(&n), "'{n}' cannot be a word: letters, digits and _ only, a letter first");
            ensure!(!WORDS.iter().any(|w| w.0 == n), "'{n}' is a word of Pounce");
            let (_, info) = app.mutate(a, &format!("Word {n}"), |p| {
                if v.is_empty() {
                    ensure!(p.vars.remove(&n).is_some(), "there is no word '{n}'");
                } else {
                    p.vars.insert(n.clone(), v.clone());
                }
                Ok(())
            })?;
            info
        }
        "fields" => {
            let ids: Vec<Id> = a.ids("ids", "media")?;
            ensure!(!ids.is_empty(), "'ids' is required (media:7, ...)");
            let vals: BTreeMap<String, String> = a
                .get("values")
                .and_then(Value::as_object)
                .context("'values' is required, e.g. {\"scene\": \"12\"}")?
                .iter()
                .map(|(k, v)| {
                    ensure!(is_word(k), "'{k}' cannot be the name of a field: letters, digits and _ only, a letter first");
                    let reserved = WORDS.iter().any(|w| w.0 == k) && !["scene", "shot", "take", "camera", "reel"].contains(&k.as_str());
                    ensure!(!reserved, "'{k}' is a word of Pounce that cannot be written by hand");
                    ensure!(v.is_string() || v.is_number() || v.is_null(), "'{k}' is a text, not {v}");
                    let v = v.as_str().map(str::to_string).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() });
                    ensure!(v.len() <= 4000, "'{k}' is too long");
                    Ok((k.clone(), v))
                })
                .collect::<Result<_>>()?;
            let (_, info) = app.mutate(a, "Fields", |p| {
                // (a field with a kind has it)
                let vals: Vec<(String, String)> = vals.iter().map(|(k, v)| Ok((k.clone(), match pn_model::drawn::field(p, k) { Some(f) => f.read(v)?, None => v.clone() }))).collect::<Result<_>>()?;
                for id in &ids {
                    let m = p.media_mut(*id)?;
                    for (k, v) in &vals {
                        if v.is_empty() { drop(m.fields.remove(k)) } else { drop(m.fields.insert(k.clone(), v.clone())) }
                    }
                }
                Ok(())
            })?;
            with(info, json!({"changed": ids.len()}))
        }
        "rename" => {
            let t = a.need("template")?.to_string();
            let start = a.i64("start").unwrap_or(1);
            let mut names: Vec<(String, String, String)> = vec![];
            let fit = |n: String| -> Result<String> {
                let n = n.trim().to_string();
                ensure!(!n.is_empty(), "the template gives an empty name");
                ensure!(n.chars().count() <= 500 && !n.chars().any(char::is_control), "'{n}' cannot be a name");
                Ok(n)
            };
            let (_, info) = if a.get("clips").is_some() {
                let v = clips()?;
                ensure!(!v.is_empty(), "no clips");
                let q = seq.clone().context("no timeline")?;
                let mut new: Vec<(Id, String)> = vec![];
                for (i, c) in v.iter().enumerate() {
                    let s = Scope { project: Some(&p), timeline: Some(&q), clip: Some(c), index: start + i as i64, count: v.len() as i64, now: now(), ..Default::default() };
                    let n = fit(expand(&t, &s)?)?;
                    names.push((cid(c.id), c.name.clone(), n.clone()));
                    new.push((c.id, n));
                }
                app.mutate(a, "Rename clips", |p| {
                    for (id, n) in new {
                        p.clip_mut(q.id, id)?.name = n;
                    }
                    Ok(())
                })?
            } else {
                let ids: Vec<Id> = a.ids("ids", "media")?;
                ensure!(!ids.is_empty(), "'clips' or 'ids' is required");
                let mut new: Vec<(Id, String)> = vec![];
                for (i, id) in ids.iter().enumerate() {
                    let m = p.media.get(id).with_context(|| format!("no media:{id}"))?;
                    let s = Scope { project: Some(&p), media: Some(m), index: start + i as i64, count: ids.len() as i64, now: now(), ..Default::default() };
                    let n = fit(expand(&t, &s)?)?;
                    names.push((mid(*id), m.name.clone(), n.clone()));
                    new.push((*id, n));
                }
                app.mutate(a, "Rename media", |p| {
                    for (id, n) in new {
                        p.media_mut(id)?.name = n;
                    }
                    Ok(())
                })?
            };
            with(info, json!({"names": names.iter().map(|n| json!({"id": n.0, "was": n.1, "name": n.2})).collect::<Vec<_>>()}))
        }
        _ => {
            let t = a.need("template")?.to_string();
            let v = clips()?;
            let q = seq.clone().context("no timeline")?;
            let v: Vec<ClipRef> = v.into_iter().filter(|c| c.kind == ClipKind::Title).collect();
            ensure!(!v.is_empty(), "no titles among the clips");
            let mut new = vec![];
            for (i, c) in v.iter().enumerate() {
                // a title speaks about what it lies over
                let under = q.video.iter().rev().filter_map(|t| t.at(c.start).map(|x| x.1)).find(|x| x.kind == ClipKind::Media);
                let m = under.and_then(|u| p.media.get(&u.media));
                let s = Scope { project: Some(&p), timeline: Some(&q), clip: Some(under.unwrap_or(c)), media: m.map(|m| &**m), index: a.i64("start").unwrap_or(1) + i as i64, count: v.len() as i64, now: now() };
                new.push((c.id, expand(&t, &s)?));
            }
            let shown = json!(new.iter().map(|(id, n)| json!({"id": cid(*id), "text": n})).collect::<Vec<_>>());
            let (_, info) = app.mutate(a, "Fill titles", |p| {
                for (id, n) in &new {
                    pn_model::rich::set_text(p.clip_mut(q.id, *id)?, n);
                }
                Ok(())
            })?;
            with(info, json!({"titles": shown}))
        }
    }
    .into())
}
