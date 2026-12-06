//! A photo comes into a set, or leaves it: by hand, one at a time, where op=group finds sets by itself. What each camera file begins with, its white balance and the
//! exposure that its camera changed are those of the set then, as if it had been found with the others, and it looks as the others do.
use super::*;
use pn_vision::alike::{self, Shot};

/// The set that is meant, or the photo that becomes one together with those that come.
fn meant(p: &Project, v: &str) -> Result<(Id, Option<Photo>)> {
    if let Some(g) = v.strip_prefix("group:").and_then(|g| g.parse::<Id>().ok()) {
        ensure!(p.groups.iter().any(|x| x.id == g), "no group:{g}");
        return Ok((g, None));
    }
    let x = photos(p, &Args::new(json!({"ids": [v]}))?)?.pop().with_context(|| format!("to: '{v}' is no set (group:30) and no photo of one (clip:12)"))?;
    Ok((x.1.group, Some(x)))
}
/// Exposure and light of a photo, as far as a set is evened by them.
fn light(p: &Project, x: &Photo) -> Option<Shot> {
    let m = p.media.get(&x.1.media)?;
    let img = pn_media::preview(std::path::Path::new(&m.path), 448).ok()?;
    Some(Shot { exposure: sets::exposure(m), bright: sets::bright(&img)?, ..Default::default() })
}
pub(super) fn join(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    ensure!(a.get("ids").is_some(), "ids: which photos come into the set");
    let (group, with_) = meant(&p0, a.need("to")?)?;
    // (one that is in it already looks as the others do again)
    let list: Vec<Photo> = photos(&p0, a)?.into_iter().filter(|x| with_.as_ref().is_none_or(|w| w.1.id != x.1.id)).collect();
    ensure!(!list.is_empty(), "it takes another photo to make a group");
    let mut there: Vec<Photo> = match (&with_, group) {
        (Some(w), 0) => vec![w.clone()],
        _ => albums(&p0).flat_map(|s| of_album(&p0, s).into_iter().map(move |c| (s.clone(), c))).filter(|x| x.1.group == group && !list.iter().any(|l| l.1.media == x.1.media)).collect(),
    };
    // (a set is in every album that has its photos: the one that these lie in is meant)
    if there.iter().any(|x| x.0.id == list[0].0.id) {
        there.retain(|x| x.0.id == list[0].0.id)
    }
    let album = there.first().context("there is no other photo in that set to go by")?.0.clone();
    ensure!(list.iter().all(|x| x.0.id == album.id), "the photos and the set are in different albums: photo(op=album, album, ids) adds a photo to another one");
    // the one that the others were evened to
    let like = there.iter().find(|x| sets::has(&x.1, sets::EVEN).is_none()).unwrap_or(&there[0]);
    let by = light(&p0, like);
    let stops: Vec<f64> = list.iter().map(|x| by.as_ref().zip(light(&p0, x)).map_or(0.0, |(l, s)| alike::evened(&[l.clone(), s], 0)[1])).collect();
    let start = sets::has(&like.1, sets::START);
    let raw = |x: &Photo| p0.media.get(&x.1.media).filter(|m| m.is_raw_photo()).cloned();
    let shot = |m: &MediaItem| sets::number(m, "raw.kelvin").map(|k| (json!(k), json!(m.info.meta.get("raw.tint").and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0)), k));
    let chosen = |m: &MediaItem| Some((decode::get(m, "raw_temperature")?, decode::get(m, "raw_tint")?, m.decode.raw.kelvin as f64)).filter(|_| m.decode.raw.kelvin > 0);
    let white = raw(like).and_then(|m| chosen(&m).or_else(|| shot(&m)));
    let as_shot = raw(like).is_some_and(|m| m.decode.raw.kelvin == 0);
    let (g, info) = app.mutate(a, "Join the group", |p| {
        let mut ids: Vec<Id> = list.iter().map(|x| x.1.id).collect();
        ids.extend(there.iter().filter(|_| group == 0).map(|x| x.1.id));
        let g = ed::group_clips(p, album.id, &ids, Some(group).filter(|g| *g != 0), "")?;
        sets::shared(p, g)?;
        if group == 0 {
            copy::as_the_set(p, album.id, like.1.id, like.1.id, g)?
        }
        for (x, by) in list.iter().zip(&stops) {
            copy::as_the_set(p, album.id, x.1.id, like.1.id, g)?;
            if *by != 0.0 || sets::has(&x.1, sets::EVEN).is_some() {
                // (first nothing, then this: what was there before does not say how it is done)
                sets::labelled(p, album.id, x.1.id, sets::EVEN, |n| { n.params = Default::default(); Ok(()) })?;
                sets::labelled(p, album.id, x.1.id, sets::EVEN, |n| n.params.set_f(schemas::node(), "exposure", *by as f32))?
            }
            if let Some(s) = start.as_ref().filter(|_| sets::has(&x.1, sets::START).is_some()) {
                sets::labelled(p, album.id, x.1.id, sets::START, |n| sets::same(n, s))?
            }
            if let (Some((k, t, kelvin)), Some(m)) = (&white, raw(x)) {
                // (what differs by less is not seen, and stays as the file says)
                if m.decode.raw.kelvin == 0 && shot(&m).is_some_and(|s| (s.2 - kelvin).abs() <= sets::WHITE) {
                    continue;
                }
                let m = p.media_mut(m.id)?;
                decode::set_json(m, "raw_temperature", k)?;
                decode::set_json(m, "raw_tint", t)?;
                // (what the set goes back to)
                if let Some(g) = p.groups.iter_mut().find(|x| as_shot && x.id == g && x.white.is_none()) {
                    g.white = Some([*kelvin as f32, t.as_f64().unwrap_or(0.0) as f32])
                }
            }
        }
        Ok(g)
    })?;
    let p = app.project();
    let n = albums(&p).flat_map(|s| of_album(&p, s)).filter(|c| c.group == g).map(|c| c.media).collect::<std::collections::HashSet<_>>().len();
    Ok(with(info, json!({"group": format!("group:{g}"), "joined": list.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>(), "photos": if n > 0 { n } else { there.len() + list.len() }})).into())
}
pub(super) fn leave(app: &App, a: &Args) -> Result<Out> {
    let p0 = app.project();
    ensure!(a.get("ids").is_some(), "ids: which photos leave their set");
    let list: Vec<Photo> = photos(&p0, a)?.into_iter().filter(|x| x.1.group != 0).collect();
    ensure!(!list.is_empty(), "none of these photos is in a set");
    let keep = a.bool("as_seen") == Some(true);
    let (_, info) = app.mutate(a, "Leave the group", |p| {
        for (s, c) in &list {
            if !keep {
                ed::ungroup_clips(p, s.id, &[c.id])?;
                continue;
            }
            // what the set does becomes its own: light, colour and effects
            let fx = p.groups.iter().find(|g| g.id == c.group).map(|g| g.fx.clone()).unwrap_or_default();
            ed::collapse_groups(p, s.id, &[c.id])?;
            let mut t = Clip { fx, ..Default::default() };
            ed::fresh_ids(p, &mut t);
            p.clip_mut(s.id, c.id)?.fx.extend(t.fx)
        }
        Ok(())
    })?;
    Ok(with(info, json!({"left": list.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>(), "as_seen": keep})).into())
}
