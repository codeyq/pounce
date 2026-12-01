//! `media_analyze op=sound`: speech, music, crowds, effects and silence in recordings, kept with them on request (ai-audio-classify).
use super::*;
use crate::heard::{self, Kind, Part};

/// Parts of one answer at most; the others are told by how many they are.
const MOST: usize = 300;
struct One {
    media: std::sync::Arc<MediaItem>,
    clip: Option<Id>,
    from: Time,
    to: Time,
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let mut list: Vec<One> = vec![];
    for id in a.ids("ids", "media")? {
        let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
        let rate = m.info.video.first().map_or(FrameRate::new(25, 1), |v| v.rate);
        let (from, to) = crate::there::range_of_media(a, m, rate)?;
        list.push(One { media: m.clone(), clip: None, from: from.unwrap_or(Time::ZERO), to: to.unwrap_or(m.info.duration) })
    }
    if a.get("clips").is_some() {
        let seq = app.seq(a)?;
        for id in a.need_clips("clips", app, &seq)? {
            let k = seq.clip(id).context("no such clip")?;
            let m = p.media.get(&k.media).with_context(|| format!("clip:{id} shows no media"))?;
            list.push(One { media: m.clone(), clip: Some(id), from: k.src_in, to: (k.src_in + k.source_span()).min(m.info.duration) })
        }
    }
    ensure!(!list.is_empty(), "give ids (media:7, …) or clips");
    // before the first of them is listened to
    for o in &list {
        crate::peaks::sounds(&o.media)?;
    }
    let total: f64 = list.iter().map(|o| (o.to - o.from).secs().max(0.1)).sum();
    let (mut out, mut found, mut done): (Vec<Value>, Vec<(Id, String, Vec<Part>)>, f64) = (vec![], vec![], 0.0);
    for o in &list {
        let secs = (o.to - o.from).secs().max(0.1);
        let s = crate::peaks::sound(app, &o.media)?;
        let what = format!("listening to {}", o.media.name);
        let v = heard::listen(&*s, o.from.secs(), o.to.secs(), &|x| {
            (c.progress)((done + x * secs) / total, &what);
            !(c.cancelled)()
        })?;
        done += secs;
        let share = heard::shares(&v);
        let mut r = json!({
            "media": mid(o.media.id), "name": o.media.name, "kind": heard::main_kind(&v).id(),
            "shares": Kind::ALL.iter().zip(share).filter(|x| x.1 > 0.0).map(|(k, s)| (k.id().to_string(), json!((s * 1e3).round() / 1e3))).collect::<serde_json::Map<_, _>>(),
            "parts": v.iter().take(MOST).map(|x| {
                let t = |s: f64| (s * 1e3).round() / 1e3;
                let mut o = json!({"from": t(x.from), "to": t(x.to), "kind": x.kind.id(), "sure": (x.sure as f64 * 100.0).round() / 100.0});
                if !x.like.is_empty() && x.like != x.kind.id() {
                    o["like"] = json!(x.like)
                }
                o
            }).collect::<Vec<_>>(),
        });
        if v.len() > MOST {
            r["more"] = json!(format!("{} parts more, behind {} s; from and to look there", v.len() - MOST, v[MOST].from))
        }
        if let Some(id) = o.clip {
            r["clip"] = json!(cid(id))
        }
        crate::partial::tell(&r);
        out.push(r);
        if o.clip.is_none() {
            found.push((o.media.id, o.media.name.clone(), v))
        }
    }
    if a.bool("write") != Some(true) {
        return Ok(json!({"results": out}).into());
    }
    let mut left = bound::Left::default();
    let r = app.mutate(a, "Classify sound", |p| {
        let mut n = 0;
        for (id, name, v) in &found {
            let Some(m) = left.media(p, *id, name) else { continue };
            m.info.meta.insert("sound.kind".into(), heard::main_kind(v).id().into());
            m.info.meta.insert("sound.heard".into(), heard::told(v));
            n += 1;
        }
        left.some(n)
    });
    let (_, info) = bound::kept(r, || format!("What was heard is not kept with the media, it is: {}", json!(out)))?;
    let mut o = with(info, json!({"results": out}));
    left.say(&mut o);
    Ok(o.into())
}
