//! What is repaired in a photograph: op=repair. Each place is a spot of the effect `retouch` of that photo: what lies there is removed, or laid over with what is
//! elsewhere; dust lies on the sensor, so it is repaired at the same place of every photo of a set (or of those that are named), each from its own surroundings.
use super::*;
use pn_vision::frames::Picture;
use pn_vision::heal::{self, Dust};
pub use pn_vision::heal::{How, Spot};
use std::sync::Arc;

pub(super) const HOW: &[&str] = &["remove", "heal", "clone", "red_eye", "dust", "people"];
pub(super) const KIND: &str = "retouch";
/// Spots of a photo.
const MOST: usize = 400;

/// What a photo has repaired.
pub fn of(c: &Clip) -> Vec<Spot> {
    c.fx.iter().find(|f| f.kind == KIND).map_or(vec![], |f| heal::spots(f.params.text("spots")))
}
fn put(p: &mut Project, album: Id, clip: Id, list: &[Spot]) -> Result<()> {
    let id = p.new_id();
    let s = schemas::video_fx(KIND).context("no effect retouch")?;
    let c = p.clip_mut(album, clip)?;
    if list.is_empty() {
        c.fx.retain(|f| f.kind != KIND);
        return Ok(());
    }
    if !c.fx.iter().any(|f| f.kind == KIND) {
        // (before everything else that is done to the picture)
        c.fx.insert(0, Effect::new(id, KIND))
    }
    let f = c.fx.iter_mut().find(|f| f.kind == KIND).context("effect")?;
    f.params.set_json(s, "spots", &json!(serde_json::to_string(list)?), None)
}
/// The picture of a photo as it is looked at. The last ones are kept: strokes come one after the other.
fn picture(m: &Arc<MediaItem>) -> Result<Arc<Picture>> {
    static LAST: Mutex<Vec<(u64, Arc<Picture>)>> = Mutex::new(vec![]);
    let key = hash64(m.path.as_bytes(), m.pictured());
    if let Some(p) = LAST.lock().iter().find(|x| x.0 == key).map(|x| x.1.clone()) {
        return Ok(p);
    }
    let p = Arc::new(vision::picture_of_photo(m, pn_vision::mask::PHOTO)?);
    let mut v = LAST.lock();
    v.insert(0, (key, p.clone()));
    v.truncate(3);
    Ok(p)
}
/// A place of a photo on its sensor, and back: cameras are held upright and lying.
fn on_sensor(m: &MediaItem, q: [f32; 2], back: bool) -> [f32; 2] {
    // (how it was turned by hand is in there)
    let quarters = m.info.video.first().map_or(0, |v| v.rotation / 90) % 4;
    heal::turned(q, if back { quarters } else { 4 - quarters })
}
fn made(how: How, s: &mut Spot, p: &Picture, others: &[Spot], seed: u64) -> Result<()> {
    (s.from, s.patches) = (None, None);
    match how {
        How::RedEye => {}
        // a small place is like one beside it; what is larger is put together
        How::Remove => {
            s.patches = heal::of_stroke(p, s, others, seed);
            ensure!(s.patches.is_some(), "there is nothing around it to make it from: a smaller radius leaves more")
        }
        _ => {
            s.from = heal::source(p, s, others);
            ensure!(s.from.is_some(), "no place was found to take it from: source=[x, y] says one, a smaller radius leaves more")
        }
    }
    Ok(())
}
pub(super) fn repair(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.begun();
    let list = photos(&p0, a)?;
    ensure!(!list.is_empty(), "there is no photo in it");
    if a.get("spot").is_some() {
        return change(app, a, &p0, &list);
    }
    let how = a.str("how").unwrap_or("remove");
    ensure!(HOW.contains(&how), "how: {}", HOW.join(", "));
    let points: Vec<[f32; 2]> = parts::places(a)?.iter().map(|q| q.map(|v| v as f32)).collect();
    let radius = a.f64("radius").unwrap_or(0.012);
    ensure!((0.0005..=0.5).contains(&radius), "radius: 0.0005 to 0.5 heights of the photo");
    let soft = a.f64("soft").unwrap_or(0.3);
    let one = |how: How, points: Vec<[f32; 2]>, radius: f32| Spot { how, points, radius, soft: soft as f32, amount: 1.0, ..Default::default() };
    let media = |x: &Photo| p0.media.get(&x.1.media).cloned().with_context(|| format!("media:{}", x.1.media));
    // (a set is of one camera and one hour; of photos that are named each that was asked for)
    let list = if how == "dust" && a.bool("alone") != Some(true) { let mut v = list.clone(); v.extend(sets::mates(&p0, &list)); v } else { list };
    let mut new: Vec<(Photo, Vec<Spot>)> = vec![];
    let mut not_seen = 0;
    match how {
        "dust" => {
            let pics: Vec<(Arc<MediaItem>, Arc<Picture>)> = list
                .iter()
                .enumerate()
                .map(|(i, x)| {
                    (c.progress)(i as f64 / list.len() as f64 * 0.5, "looking for dust");
                    ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
                    let m = media(x)?;
                    Ok((m.clone(), picture(&m)?))
                })
                .collect::<Result<_>>()?;
            let spots: Vec<Dust> = match points.is_empty() {
                // dust that a person shows is there, however it looks elsewhere
                false => points.iter().map(|q| Dust { at: on_sensor(&pics[0].0, *q, false), radius: radius as f32, size: radius as f32 * 0.6, dark: 0.0, sure: 0.0 }).collect(),
                true => {
                    let found: Vec<Vec<Dust>> = pics.iter().map(|(m, p)| heal::dust(p, a.f64("sensitivity").unwrap_or(0.5) as f32).into_iter().map(|d| Dust { at: on_sensor(m, d.at, false), ..d }).collect()).collect();
                    let mut all: Vec<Dust> = vec![];
                    for d in found.concat() {
                        let near = |o: &Dust| (o.at[0] - d.at[0]).hypot(o.at[1] - d.at[1]) < (o.radius + d.radius) * 0.8;
                        if all.iter().any(near) {
                            continue;
                        }
                        // the same in the others, where one can tell; one photo alone has to be sure
                        let says: Vec<bool> = pics.iter().filter_map(|(m, p)| heal::same_dust(p, &Dust { at: on_sensor(m, d.at, true), ..d })).collect();
                        let yes = says.iter().filter(|v| **v).count();
                        if if says.len() > 1 { yes >= 2 && yes * 2 > says.len() } else { d.sure > 7.0 } {
                            all.push(d)
                        } else {
                            not_seen += 1
                        }
                    }
                    all
                }
            };
            for (i, (x, (m, p))) in list.iter().zip(&pics).enumerate() {
                (c.progress)(0.5 + i as f64 / list.len() as f64 * 0.5, "repairing");
                let mut has = of(&x.1);
                let mut v = vec![];
                for d in &spots {
                    let at = on_sensor(m, d.at, true);
                    if has.iter().any(|s| s.dust && heal::far(&s.points, at, 1.5) < s.radius) {
                        continue;
                    }
                    let mut s = Spot { dust: true, soft: 0.4, ..one(How::Heal, vec![at], d.radius) };
                    if made(How::Heal, &mut s, p, &has, 1).is_ok() {
                        has.push(s.clone());
                        v.push(s)
                    }
                }
                new.push((x.clone(), v))
            }
        }
        "people" | "red_eye" if points.is_empty() => {
            for (i, x) in list.iter().enumerate() {
                (c.progress)(i as f64 / list.len() as f64, "looking");
                ensure!(!(c.cancelled)(), "cancelled; nothing was changed");
                let p = picture(&media(x)?)?;
                let v = if how == "red_eye" {
                    heal::red_eyes(&p)?.into_iter().map(|(q, r)| one(How::RedEye, vec![q], r)).collect()
                } else {
                    let m = heal::people_behind(&p)?;
                    m.iter().enumerate().filter_map(|(k, m)| Some(Spot { patches: Some(heal::of_mask(&p, m, k as u64)?), name: format!("person {}", k + 1), ..one(How::Remove, vec![], 0.0) })).collect()
                };
                new.push((x.clone(), v))
            }
            ensure!(new.iter().any(|x| !x.1.is_empty()), "{}", if how == "red_eye" { "no red eye was found; points=[[x, y]] says where one is" } else { "nobody was found behind those whom it is of; how=remove with a stroke takes anything" })
        }
        _ => {
            ensure!(!points.is_empty(), "points: a place, or a stroke over what is to be repaired, [x, y] in shares of the photo");
            ensure!(points.len() <= 512, "points: at most 512");
            let kind = match how { "heal" => How::Heal, "clone" => How::Clone, "red_eye" => How::RedEye, "people" => bail!("points: people are found; how=remove takes what a stroke is over"), _ => How::Remove };
            for x in &list {
                let mut s = one(kind, points.clone(), radius as f32);
                let has = of(&x.1);
                match from(a)? {
                    Some(q) if matches!(kind, How::Heal | How::Clone) => s.from = Some([q[0] - points[0][0], q[1] - points[0][1]]),
                    Some(_) => bail!("source is of heal and clone; what is removed is put together from around it"),
                    None => made(kind, &mut s, &*picture(&media(x)?)?, &has, 1)?,
                }
                new.push((x.clone(), vec![s]))
            }
        }
    }
    let (ids, info) = app.mutate(a, "Repair", |p| {
        let mut ids = vec![];
        for ((s, c), v) in new.iter().filter(|x| !x.1.is_empty()) {
            let mut has = p.seq(s.id).and_then(|q| q.clip(c.id)).map(|c| of(c)).context("photo")?;
            ensure!(has.len() + v.len() <= MOST, "a photo has at most {MOST} repaired places");
            let next = has.iter().map(|x| x.id).max().unwrap_or(0);
            has.extend(v.iter().enumerate().map(|(i, x)| Spot { id: next + 1 + i as u32, ..x.clone() }));
            ids.push(json!({"photo": cid(c.id), "spots": (next + 1..=next + v.len() as u32).collect::<Vec<_>>()}));
            put(p, s.id, c.id, &has)?
        }
        Ok(ids)
    })?;
    let mut o = json!({"repaired": ids, "places": new.iter().map(|x| x.1.len()).sum::<usize>()});
    if not_seen > 0 {
        o["not_taken"] = json!(format!("{not_seen} dark spots that the other photos have not, or that one photo alone cannot be sure of"))
    }
    Ok(with(info, o).into())
}
fn from(a: &Args) -> Result<Option<[f32; 2]>> {
    if a.get("source").is_none() {
        return Ok(None);
    }
    let v: Vec<f32> = a.list("source").iter().filter_map(Value::as_f64).map(|v| v as f32).collect();
    ensure!(v.len() == 2 && v.iter().all(|x| (-1.0..=2.0).contains(x)), "source: [x, y], the place that it is taken from, in shares of the photo");
    Ok(Some([v[0], v[1]]))
}
/// A spot that is there: moved, larger, taken from elsewhere, off, made anew, or gone. Of dust the same of every photo of its set.
fn change(app: &App, a: &Args, p0: &Project, list: &[Photo]) -> Result<Out> {
    let id = a.i64("spot").context("spot: its number; photo(op=get) tells them")? as u32;
    ensure!(list.len() == 1, "spot: of one photo");
    let x = &list[0];
    let has = of(&x.1);
    let was = has.iter().find(|s| s.id == id).with_context(|| format!("{} has no spot {id}; it has {}", cid(x.1.id), has.iter().map(|s| s.id.to_string()).collect::<Vec<_>>().join(", ")))?.clone();
    let mut now = was.clone();
    let points = parts::places(a)?;
    if !points.is_empty() {
        now.points = points.iter().map(|q| q.map(|v| v as f32)).collect()
    }
    if let Some(r) = a.f64("radius") {
        ensure!((0.0005..=0.5).contains(&r), "radius: 0.0005 to 0.5 heights of the photo");
        now.radius = r as f32
    }
    if let Some(s) = a.f64("soft") {
        now.soft = s as f32
    }
    if let Some(v) = a.f64("amount") {
        now.amount = (v / 100.0) as f32
    }
    if let Some(v) = a.bool("off") {
        now.off = v
    }
    let others: Vec<Spot> = has.iter().filter(|s| s.id != id).cloned().collect();
    if let Some(h) = a.str("how") {
        now.how = match h { "remove" => How::Remove, "heal" => How::Heal, "clone" => How::Clone, "red_eye" => How::RedEye, _ => bail!("how: remove, heal, clone or red_eye") }
    }
    let again = a.bool("again") == Some(true);
    let gone = a.bool("remove_it") == Some(true);
    if let Some(q) = from(a)? {
        ensure!(matches!(now.how, How::Heal | How::Clone) && !now.points.is_empty(), "source is of heal and clone; again makes another filling");
        now.from = Some([q[0] - now.points[0][0], q[1] - now.points[0][1]])
    } else if !gone && !now.points.is_empty() && (again || now.how != was.how || (now.how == How::Remove && (now.points != was.points || now.radius != was.radius))) {
        let m = p0.media.get(&x.1.media).cloned().context("media")?;
        let mut not = others.clone();
        if let (true, Some(f)) = (again, was.from) {
            // (not from where it was taken before)
            not.push(Spot { id: u32::MAX, points: was.points.iter().map(|q| [q[0] + f[0], q[1] + f[1]]).collect(), radius: was.radius, ..Default::default() })
        }
        let seed = hash64(&serde_json::to_vec(&was)?, 5);
        made(now.how, &mut now, &*picture(&m)?, &not, seed)?
    }
    // dust that goes, or is off, is that in every photo of the set
    let mates = if was.dust && a.bool("alone") != Some(true) { sets::mates(p0, list) } else { vec![] };
    let (n, info) = app.mutate(a, "Repair", |p| {
        let mut n = 1;
        let v: Vec<Spot> = has.iter().filter(|s| !gone || s.id != id).map(|s| if s.id == id { now.clone() } else { s.clone() }).collect();
        put(p, x.0.id, x.1.id, &v)?;
        let place = |x: &Photo, q: [f32; 2]| p0.media.get(&x.1.media).map(|m| on_sensor(m, q, false));
        let here = was.points.first().and_then(|q| place(x, *q));
        for m in &mates {
            let mut v = of(&m.1);
            let same = |s: &Spot| s.dust && s.points.first().and_then(|q| place(m, *q)).zip(here).is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < was.radius);
            if v.iter().any(same) {
                n += 1;
                if gone { v.retain(|s| !same(s)) } else { v.iter_mut().filter(|s| same(s)).for_each(|s| (s.off, s.amount) = (now.off, now.amount)) }
                put(p, m.0.id, m.1.id, &v)?
            }
        }
        Ok(n)
    })?;
    Ok(with(info, json!({"spot": id, "photos": n, "removed": gone})).into())
}
/// What was repaired in a photo.
pub(super) fn told(c: &Clip) -> Vec<Value> {
    let r = |v: f32| round(v as f64, 5);
    of(c)
        .iter()
        .map(|s| {
            let mut o = json!({"spot": s.id, "how": s.how, "at": s.points.first().map(|q| q.map(r)), "radius": r(s.radius), "on": !s.off});
            if let (Some(f), Some(q)) = (s.from, s.points.first()) {
                o["from"] = json!([r(q[0] + f[0]), r(q[1] + f[1])])
            }
            if s.dust {
                o["dust"] = json!(true)
            }
            if !s.name.is_empty() {
                o["name"] = json!(s.name)
            }
            o
        })
        .collect()
}
