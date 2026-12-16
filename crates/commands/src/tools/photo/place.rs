//! Where photos were taken: as their files say it (cameras with a receiver, phones, drones), as somebody says it here, or as a track of where they were says it at
//! the moment that each was taken (GPX of a phone or a watch, for cameras without a receiver). A place that is told is kept with the photo (the field `gps`): exports
//! that keep the place write it, sidecars say it, and the search finds it (`place:`).
use super::*;
use pn_interchange::gpx;
use rayon::prelude::*;
use std::path::Path;
use std::sync::Arc;

/// Minutes that two points of a track may lie apart and still be one way between them, unless `within` says otherwise.
const WITHIN: f64 = 10.0;
/// What the file says to the digits that it has (four: ten metres) is no other place.
pub(super) const SAME: f64 = 5e-5;

/// The place that was told here, not what the file says.
pub(super) fn told(m: &MediaItem) -> Option<[f64; 2]> {
    m.fields.get("gps").and_then(|g| pn_model::place_of(g))
}
fn of_file(m: &MediaItem) -> Option<[f64; 2]> {
    m.info.meta.get("gps").and_then(|g| pn_model::place_of(g))
}
/// Tells where a photo was taken; None takes back what was told, and what its file says is its place again.
pub(super) fn set(m: &mut MediaItem, at: Option<[f64; 2]>) {
    match at {
        Some(a) if of_file(m).is_none_or(|o| (o[0] - a[0]).abs() > SAME || (o[1] - a[1]).abs() > SAME) => drop(m.fields.insert("gps".into(), pn_model::place_text(a))),
        _ => drop(m.fields.remove("gps")),
    }
}
/// A place as it is said: [lat, lon] or "lat, lon".
fn place(v: &Value) -> Result<[f64; 2]> {
    let bad = || anyhow!("at: {v} is no place: [latitude, longitude] in degrees, south and west below 0 ([48.8584, 2.2945])");
    match v {
        Value::Array(x) if x.len() == 2 => {
            let n: Vec<f64> = x.iter().map(|n| n.as_f64().ok_or_else(bad)).collect::<Result<_>>()?;
            pn_model::place_of(&format!("{}, {}", n[0], n[1])).ok_or_else(bad)
        }
        Value::String(s) => pn_model::place_of(s).ok_or_else(bad),
        _ => Err(bad()),
    }
}
/// When a photo was taken, in seconds since 1970 of its camera's clock, and the zone of that clock if the file says it.
fn when(m: &MediaItem) -> Option<(f64, Option<i64>)> {
    let date = m.info.meta.get("date")?;
    let (t, zone) = gpx::moment(date)?;
    Some((t, zone.or_else(|| m.info.meta.get("date.zone").and_then(|z| gpx::moment(&format!("1970-01-01T00:00:00{z}"))?.1))))
}
pub(super) fn locate(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let ids = media(&p0, a)?;
    let mut all: Vec<Arc<MediaItem>> = ids.iter().map(|i| still(&p0, *i)).collect::<Result<_>>()?;
    let off = a.bool("off") == Some(true);
    let at = a.get("at").map(place).transpose()?;
    let tracks = a.strings("track");
    ensure!([off, at.is_some(), !tracks.is_empty()].iter().filter(|x| **x).count() == 1, "say one of: at (a place), track (the GPX files of where one was), off (what was told goes)");
    // a track of a whole album places those of it that have no place: what their cameras wrote, and what was told by hand, stays (ids name others)
    let mut kept: Vec<Value> = vec![];
    if !tracks.is_empty() && a.get("ids").is_none() {
        all.retain(|m| {
            if m.located().is_some() {
                kept.push(json!(mid(m.id)))
            }
            m.located().is_none()
        })
    }
    // ---- where each one goes
    let mut placed: Vec<(Id, Option<[f64; 2]>)> = vec![];
    let mut left: Vec<Value> = vec![];
    let mut zones: Vec<f64> = vec![];
    if !tracks.is_empty() {
        let mut track = vec![];
        for f in &tracks {
            let f = abs_path(f);
            let d = pn_base::bounded::read(&f, 256 << 20).with_context(|| format!("cannot read {}", f.display()))?;
            track.extend(gpx::read(&d).with_context(|| format!("{}", f.display()))?)
        }
        track.sort_by(|a, b| a.t.total_cmp(&b.t));
        ensure!(!track.is_empty(), "the track has no point with a time: it cannot say where somebody was when");
        let gap = a.f64("minutes").unwrap_or(WITHIN);
        ensure!((0.0..=24.0 * 60.0).contains(&gap), "minutes {}: 0 to 1440 (a day)", gap);
        let gap = gap * 60.0;
        let offset = a.f64("offset");
        ensure!(offset.is_none_or(|h| (-14.0..=14.0).contains(&h)), "offset {}: -14 to 14 hours", offset.unwrap_or_default());
        let offset = offset.map(|h| (h * 3600.0).round() as i64);
        // (an older file says nothing of the zone of its clock: its own data, read again)
        let zone_of: Vec<Option<i64>> = all.par_iter().map(|m| (offset.is_none() && when(m).is_some_and(|w| w.1.is_none())).then(|| pn_media::says(Path::new(&m.path)).ok()?.get("date.zone").and_then(|z| gpx::moment(&format!("1970-01-01T00:00:00{z}"))?.1)).flatten()).collect();
        for (m, z) in all.iter().zip(zone_of) {
            if (c.cancelled)() {
                bail!("stopped")
            }
            let Some((t, own)) = when(m) else {
                left.push(json!({"media": mid(m.id), "why": "it does not say when it was taken"}));
                continue;
            };
            // the zone of the clock: as the call says it, as the file does, else as this Mac's is at that moment
            let zone = offset.or(own).or(z).unwrap_or_else(|| pn_base::sys::zone_offset_at_local(t as i64));
            zones.push(zone as f64 / 3600.0);
            match gpx::at(&track, t - zone as f64, gap) {
                Some(x) => placed.push((m.id, Some(x))),
                None => left.push(json!({"media": mid(m.id), "why": "the track says nothing of where one was then", "taken": m.info.meta.get("date")})),
            }
        }
    } else {
        placed = all.iter().map(|m| (m.id, if off { None } else { at })).collect();
    }
    // an item of an older version has the place that its camera wrote only as told: what goes is the told one, and the file's comes back
    let files: Vec<(Id, [f64; 2])> = if off {
        all.par_iter().filter(|m| told(m).is_some() && of_file(m).is_none() && !m.offline).filter_map(|m| Some((m.id, super::info::file_place(Path::new(&m.path))?))).collect()
    } else {
        vec![]
    };
    // (what is told already, or what the file says, changes nothing)
    let n = placed.iter().filter(|(id, x)| p0.media.get(id).is_some_and(|m| { let mut k = (**m).clone(); set(&mut k, *x); k.fields.get("gps") != m.fields.get("gps") })).count();
    let rows: Vec<Value> = placed.iter().map(|(id, x)| json!({"media": mid(*id), "place": x.map(|x| [round(x[0], 6), round(x[1], 6)])})).collect();
    let mut o = json!({"placed": rows});
    if !left.is_empty() {
        o["left"] = json!(left)
    }
    if !kept.is_empty() {
        o["had_a_place"] = json!(kept)
    }
    if let (Some(lo), Some(hi)) = (zones.iter().copied().reduce(f64::min), zones.iter().copied().reduce(f64::max)) {
        o["clock"] = json!(if lo == hi { format!("UTC{lo:+}") } else { format!("UTC{lo:+} to UTC{hi:+}") })
    }
    ensure!(!placed.is_empty() || left.is_empty(), "none of these {} photos was taken while the track was recorded, or says when it was taken (offset: the hours that the camera's clock is ahead of UTC)", left.len());
    if n == 0 {
        o["unchanged"] = json!(true);
        return Ok(o.into());
    }
    let (_, info) = app.mutate(a, if off { "Forget places" } else { "Set places" }, |p| {
        for (id, at) in &files {
            p.media_mut(*id)?.info.meta.insert("gps".into(), pn_model::place_text(*at));
        }
        for (id, x) in &placed {
            set(p.media_mut(*id)?, *x)
        }
        Ok(())
    })?;
    Ok(with(info, o).into())
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A photo of a camera with a receiver, as an import has it: its place is what the file says, not one that was told; told again it is no other place,
    /// another one is told, and when that is taken back the file's counts again.
    #[test]
    fn a_place_that_the_file_says_is_not_told_again() {
        let dir = std::env::temp_dir().join(format!("pn-place-told-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("DSC_0001.jpg");
        let img = pn_media::Image { w: 64, h: 48, px: vec![[0.4, 0.5, 0.3, 1.0]; 64 * 48], color_space: "srgb".into() };
        let said = pn_media::Said { place: true, at: Some([48.8584, 2.2945]), ..Default::default() };
        std::fs::write(&f, pn_media::encode_said(img, pn_media::ImageFormat::Jpeg, 0.9, Some(&said), None).unwrap()).unwrap();
        let m = pn_engine::import::item(&f);
        std::fs::remove_file(&f).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        let mut m = m.unwrap();
        assert_eq!((told(&m), m.located()), (None, Some([48.8584, 2.2945])), "as it was imported: {:?}", m.info.meta);
        set(&mut m, Some([48.85843, 2.29448]));
        assert_eq!((told(&m), m.located()), (None, Some([48.8584, 2.2945])));
        set(&mut m, Some([-33.856784, 151.215297]));
        assert_eq!((told(&m), m.located()), (Some([-33.856784, 151.215297]), Some([-33.856784, 151.215297])));
        set(&mut m, None);
        assert_eq!((told(&m), m.located()), (None, Some([48.8584, 2.2945])));
        for (v, ok) in [(json!([48.8584, 2.2945]), true), (json!("48.8584, -2.2945"), true), (json!([91, 0]), false), (json!([0, 0]), false), (json!("Paris"), false), (json!(3), false)] {
            assert_eq!(place(&v).is_ok(), ok, "{v}")
        }
    }
}
