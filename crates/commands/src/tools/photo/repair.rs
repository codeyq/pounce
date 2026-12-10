//! What is repaired in a photograph: op=repair. Each place is a spot of the effect `retouch` of that photo: what lies there is removed, or laid over with what is
//! elsewhere; dust lies on the sensor, so it is repaired at the same place of every photo of a set (or of those that are named), each from its own surroundings.
use super::*;
use pn_vision::frames::Picture;
use pn_vision::heal::{self, Dust};
use pn_vision::mask::Mask;
pub use pn_vision::heal::{How, Spot, outline};
use std::sync::Arc;

pub(super) const HOW: &[&str] = &["remove", "heal", "clone", "red_eye", "dust", "people"];
pub(super) const KIND: &str = "retouch";
/// Spots of a photo.
const MOST: usize = 400;
const LEFT: &str = "something that the stroke is over goes on beyond it and is cut off there (left_at): a stroke over the rest of it takes that too";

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
pub(in crate::tools) fn picture(m: &Arc<MediaItem>) -> Result<Arc<Picture>> {
    static LAST: Mutex<Vec<(u64, Arc<Picture>)>> = Mutex::new(vec![]);
    let key = hash64(m.path.as_bytes(), m.pictured());
    if let Some(p) = LAST.lock().iter().find(|x| x.0 == key).map(|x| x.1.clone()) {
        return Ok(p);
    }
    let p = Arc::new(seen(m)?);
    let mut v = LAST.lock();
    v.insert(0, (key, p.clone()));
    v.truncate(3);
    Ok(p)
}
/// The same, read anew.
pub(super) fn seen(m: &Arc<MediaItem>) -> Result<Picture> {
    let p = vision::picture_of_photo(m, pn_vision::mask::PHOTO)?;
    // (camera RAW is dark until it is developed, and what is dark all looks alike)
    Ok(if m.is_raw_photo() { pn_vision::sky::photo::lit(&p).unwrap_or(p) } else { p })
}
/// Where people are in it, found once.
fn people(p: &Arc<Picture>) -> Result<Arc<Mask>> {
    static LAST: Found = Mutex::new(vec![]);
    static LOOKS: Mutex<()> = Mutex::new(());
    let _l = LOOKS.lock();
    match known(&LAST, p) {
        Some(m) => Ok(m),
        None => Ok(keep(&LAST, p, heal::people(p)?)),
    }
}
type Found = Mutex<Vec<(std::sync::Weak<Picture>, Arc<Mask>)>>;
fn known(of: &Found, p: &Arc<Picture>) -> Option<Arc<Mask>> {
    of.lock().iter().find(|x| x.0.upgrade().is_some_and(|q| Arc::ptr_eq(&q, p))).map(|x| x.1.clone())
}
fn keep(of: &Found, p: &Arc<Picture>, m: Mask) -> Arc<Mask> {
    let m = Arc::new(m);
    let mut v = of.lock();
    v.retain(|x| x.0.strong_count() > 0);
    v.push((Arc::downgrade(p), m.clone()));
    m
}
static SKY: Found = Mutex::new(vec![]);
/// Where the sky is in it, found once.
fn sky(p: &Arc<Picture>) -> Result<Arc<Mask>> {
    // (who comes while it is looked for waits for that)
    static LOOKS: Mutex<()> = Mutex::new(());
    let _l = LOOKS.lock();
    if let Some(m) = known(&SKY, p) {
        return Ok(m);
    }
    let (w, h) = (p.w / 2, p.h / 2);
    let mean = |x: u32, y: u32| { let at = |i: u32, j: u32, c: usize| p.bgra[((y * 2 + j) * p.w + x * 2 + i) as usize * 4 + c] as u16; [0, 1, 2, 3].map(|c| ((at(0, 0, c) + at(1, 0, c) + at(0, 1, c) + at(1, 1, c)) / 4) as u8) };
    let small = (w.max(h) >= 1024).then(|| Picture { w, h, bgra: (0..w * h).flat_map(|i| mean(i % w, i / w)).collect() });
    Ok(keep(&SKY, p, pn_vision::mask::sky_of_photo(small.as_ref().unwrap_or(p), false)?))
}
/// The same, or nothing if nothing near a stroke looks like it: to look closely takes a while.
fn sky_at(p: &Arc<Picture>, s: &Spot) -> Result<Option<Arc<Mask>>> {
    static QUICK: Found = Mutex::new(vec![]);
    if let Some(m) = known(&SKY, p) {
        return Ok(Some(m));
    }
    let quick = known(&QUICK, p).unwrap_or_else(|| keep(&QUICK, p, pn_vision::sky::mask(p)));
    let end = |k: usize, f: fn(f32, f32) -> f32| s.points.iter().map(|q| q[k]).reduce(f).unwrap_or(0.5);
    let wide = (s.radius * 3.0).max(0.1);
    let near = |k: usize, n: i32| { let (a, b) = (end(k, f32::min) - wide, end(k, f32::max) + wide); a + (b - a) * n as f32 / 23.0 };
    let some = (0..24 * 24).map(|n| [near(0, n % 24), near(1, n / 24)]).any(|q| q.iter().all(|v| (0.0..=1.0).contains(v)) && quick.at(q) > 0.3);
    if some { sky(p).map(Some) } else { Ok(None) }
}
/// A photo is looked at soon: a brush was taken up.
pub fn soon(m: &Arc<MediaItem>) {
    let m = m.clone();
    sys::spawn("pounce.photo", sys::Qos::Utility, move || {
        if let Ok(p) = picture(&m) {
            let _ = (people(&p), sky(&p));
        }
    });
}
/// A place of a photo on its sensor, and back: cameras are held upright and lying.
fn on_sensor(m: &MediaItem, q: [f32; 2], back: bool) -> [f32; 2] {
    // (how it was turned by hand is in there)
    let quarters = m.info.video.first().map_or(0, |v| v.rotation / 90) % 4;
    heal::turned(q, if back { quarters } else { 4 - quarters })
}
/// `whole`: what was said of it; nobody said anything: a stroke that leaves a little of a thing takes it along.
fn made(how: How, s: &mut Spot, p: &Arc<Picture>, others: &[Spot], seed: u64, was: Option<&Spot>, whole: Option<bool>) -> Result<()> {
    (s.from, s.patches, s.more, s.large) = (None, None, false, 0.0);
    match how {
        How::RedEye => {}
        // a small place is like one beside it; what is larger is put together
        How::Remove => {
            // (a speck is no thing)
            let (people, sky) = std::thread::scope(|t| { let s = t.spawn(|| sky_at(p, s)); (people(p), s.join().unwrap_or_else(|e| std::panic::resume_unwind(e))) });
            let (people, sky) = (people?, sky?);
            let thing = if s.whole || s.radius > 0.008 { heal::thing(p, s, Some(&people))? } else { None };
            ensure!(whole != Some(true) || thing.is_some(), "nothing that the stroke is over stands out as one thing: a stroke over all of it takes it");
            let part = thing.as_ref().is_some_and(|t| t.under < 0.88);
            // (a stroke is a hint: where it is over a good part of a thing, the thing is meant)
            let all = thing.filter(|t| whole != Some(false) && (s.whole || t.under > 0.5));
            let left = if whole != Some(false) && s.radius > 0.008 { heal::rest(p, s, Some(&*people).filter(|m| all.is_some() && heal::over(m, s))) } else { None };
            s.whole = all.is_some() || left.is_some();
            s.more = !s.whole && part;
            let around = heal::Around { not: others, people: Some(&people), sky: sky.as_deref(), thing: all.as_ref(), left: left.as_ref(), was: was.and_then(|s| s.patches.as_ref()) };
            let (mut patches, off, left) = heal::of_stroke(p, s, &around, seed).context("there is nothing around it to make it from: a smaller radius leaves more")?;
            patches.left = left;
            (s.large, s.patches) = (heal::too_much(patches.share(), off), Some(patches))
        }
        _ => {
            s.from = heal::source(p, s, others, if s.dust { None } else { Some(people(p)?) }.as_deref());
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
                    if made(How::Heal, &mut s, p, &has, 1, None, None).is_ok() {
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
                    let o = heal::people_behind(&p)?;
                    o.away.iter().enumerate().filter_map(|(k, m)| Some(Spot { patches: Some(heal::of_mask(&p, m, &o, k as u64)?), name: format!("person {}", k + 1), ..one(How::Remove, vec![], 0.0) })).collect()
                };
                new.push((x.clone(), v))
            }
            ensure!(new.iter().any(|x| !x.1.is_empty()), "{}", if how == "red_eye" { "no red eye was found; how=red_eye with points=[[x, y]] takes the one that is there" } else { "nobody was found behind those whom it is of; how=remove with a stroke takes anything" })
        }
        _ => {
            ensure!(!points.is_empty(), "points: a place, or a stroke over what is to be repaired, [x, y] in shares of the photo");
            ensure!(points.len() <= 512, "points: at most 512");
            let kind = match how { "heal" => How::Heal, "clone" => How::Clone, "red_eye" => How::RedEye, "people" => bail!("points: people are found; how=remove takes what a stroke is over"), _ => How::Remove };
            let mut not = None;
            for x in &list {
                if kind == How::RedEye && a.get("source").is_none() {
                    // a press is a hint: the pupil that is there is meant, as large as it is; without a size whatever is red near by
                    let p = picture(&media(x)?)?;
                    let said = a.f64("radius").map(|r| r as f32 * 1.3);
                    let near = |q: &[f32; 2]| said.map_or_else(|| [0.02, 0.05, 0.12].iter().find_map(|r| heal::pupil(&p, *q, *r)), |r| heal::pupil(&p, *q, r));
                    let v: Vec<Spot> = points.iter().filter_map(|q| near(q).or(said.map(|r| (*q, r / 1.3)))).map(|(q, r)| one(kind, vec![q], r)).collect();
                    if v.is_empty() {
                        not = Some(anyhow!("there is no red pupil at {:?} of '{}'; radius (0.0005 to 0.5 heights of the photo) says how large it is", points[0], x.1.name))
                    } else {
                        new.push((x.clone(), v))
                    }
                    continue;
                }
                let mut s = Spot { whole: kind == How::Remove && a.bool("whole") == Some(true), ..one(kind, points.clone(), radius as f32) };
                let has = of(&x.1);
                match from(a)? {
                    Some(q) if matches!(kind, How::Heal | How::Clone) => s.from = Some([q[0] - points[0][0], q[1] - points[0][1]]),
                    Some(_) => bail!("source is of heal and clone; what is removed is put together from around it"),
                    // (of several photos those are repaired where it can be done)
                    None => if let Err(e) = made(kind, &mut s, &picture(&media(x)?)?, &has, 1, None, a.bool("whole")) {
                        not = Some(e);
                        continue
                    },
                }
                new.push((x.clone(), vec![s]))
            }
            if let Some(e) = not.filter(|_| new.is_empty()) {
                return Err(e)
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
    let none: Vec<String> = new.iter().filter(|x| x.1.is_empty()).map(|x| cid(x.0.1.id)).collect();
    if !none.is_empty() && how != "dust" {
        o["found_nothing_in"] = json!(none)
    }
    if new.iter().flat_map(|x| &x.1).any(|s| s.more) {
        o["part_of"] = json!("the stroke is over a part of a thing that stands out: repair(spot, whole=true) takes all of it")
    }
    let left: Vec<[f32; 2]> = new.iter().flat_map(|x| &x.1).flat_map(|s| s.left().iter().map(|q| q.map(|v| (v * 1e4).round() / 1e4))).collect();
    if !left.is_empty() {
        o["left"] = json!(LEFT);
        o["left_at"] = json!(left)
    }
    if let Some(v) = new.iter().flat_map(|x| &x.1).map(|s| s.large).filter(|v| *v > 0.0).max_by(f32::total_cmp) {
        // (no advice: smaller pieces one after the other left the ghost of a face where the whole left blocks, and again=true other blocks)
        o["large"] = json!(format!("{:.0} % of the photo is replaced: so much mostly leaves traces", (v * 100.0).max(1.0)))
    }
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
/// A spot that is there: moved, larger, taken from elsewhere, off, made anew, or gone. Of dust the same of every photo of its set; of other photos that are named that
/// which was made at the same place with it.
fn change(app: &App, a: &Args, p0: &Project, list: &[Photo]) -> Result<Out> {
    let id = a.i64("spot").context("spot: its number of the first photo; photo(op=get) tells them")? as u32;
    let x = &list[0];
    let has = of(&x.1);
    let was = has.iter().find(|s| s.id == id).with_context(|| format!("{} has no spot {id}; it has {}", cid(x.1.id), has.iter().map(|s| s.id.to_string()).collect::<Vec<_>>().join(", ")))?.clone();
    let gone = a.bool("remove_it") == Some(true);
    let now = changed(a, p0, x, &has, &was, gone)?;
    let with_it = |s: &&Spot| (s.how, s.dust, s.radius, &s.points) == (was.how, was.dust, was.radius, &was.points) && !s.points.is_empty();
    let also: Vec<(&Photo, Vec<Spot>)> = list[1..]
        .iter()
        .filter_map(|x| {
            let has = of(&x.1);
            let was = has.iter().find(with_it)?.clone();
            // (where it cannot be done it stays as it is)
            let now = changed(a, p0, x, &has, &was, gone).ok()?;
            Some((x, has.into_iter().filter(|s| !gone || s.id != was.id).map(|s| if s.id == was.id { now.clone() } else { s }).collect()))
        })
        .collect();
    // dust that goes, or is off, is that in every photo of the set
    let mates = if was.dust && a.bool("alone") != Some(true) { sets::mates(p0, list) } else { vec![] };
    let (n, info) = app.mutate(a, "Repair", |p| {
        let mut n = 1 + also.len();
        let v: Vec<Spot> = has.iter().filter(|s| !gone || s.id != id).map(|s| if s.id == id { now.clone() } else { s.clone() }).collect();
        put(p, x.0.id, x.1.id, &v)?;
        also.iter().try_for_each(|(x, v)| put(p, x.0.id, x.1.id, v))?;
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
/// What becomes of a spot of one photo.
fn changed(a: &Args, p0: &Project, x: &Photo, has: &[Spot], was: &Spot, gone: bool) -> Result<Spot> {
    let id = was.id;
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
        ensure!(v <= 100.0, "amount: 0 to 100 of a repaired place");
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
    if let Some(v) = a.bool("whole") {
        ensure!(!v || (now.how == How::Remove && !now.points.is_empty()), "whole: of how=remove, where a stroke is over a part of a thing");
        now.whole = v
    }
    if let Some(q) = from(a)? {
        ensure!(matches!(now.how, How::Heal | How::Clone) && !now.points.is_empty(), "source is of heal and clone; again makes another filling");
        now.from = Some([q[0] - now.points[0][0], q[1] - now.points[0][1]])
    } else if !gone && !now.points.is_empty() && (again || now.how != was.how || now.whole != was.whole || (now.how == How::Remove && (now.points != was.points || now.radius != was.radius))) {
        let m = p0.media.get(&x.1.media).cloned().context("media")?;
        let mut not = others.clone();
        if let (true, Some(f)) = (again, was.from) {
            // (not from where it was taken before)
            not.push(Spot { id: u32::MAX, points: was.points.iter().map(|q| [q[0] + f[0], q[1] + f[1]]).collect(), radius: was.radius, ..Default::default() })
        }
        let seed = hash64(&serde_json::to_vec(was)?, 5);
        made(now.how, &mut now, &picture(&m)?, &not, seed, Some(was).filter(|_| again), a.bool("whole"))?
    }
    Ok(now)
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
            if s.whole {
                o["whole"] = json!(true)
            }
            if s.more {
                o["part_of"] = json!("a thing that stands out: whole=true takes all of it")
            }
            if !s.left().is_empty() {
                o["left"] = json!(LEFT);
                o["left_at"] = json!(s.left().iter().map(|q| q.map(r)).collect::<Vec<_>>())
            }
            if s.large > 0.0 {
                o["large"] = json!(format!("{:.0} % of the photo is replaced: so much mostly leaves traces", (s.large * 100.0).max(1.0)))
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

#[cfg(test)]
mod tests {
    use super::*;
    /// Something even and blue below a wall looks like a sky at first and is none.
    #[test]
    fn what_is_blue_below_is_no_sky() {
        let (w, h) = (600u32, 400u32);
        let px = |i: u32| {
            let (x, y) = (((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32);
            let g = (((x * 60.0).floor() * 127.1 + (y * 60.0).floor() * 311.7).sin() * 43758.547f32).rem_euclid(1.0);
            (if y < 0.45 { [0.5, 0.4, 0.3].map(|v| v * (0.4 + 0.6 * g)) } else { [0.35, 0.55, 0.85] }).map(|v: f32| (v * 255.0) as u8)
        };
        let p = Arc::new(Picture::from_rgb(w, h, &(0..w * h).flat_map(px).collect::<Vec<_>>()));
        assert!(pn_vision::sky::mask(&p).area() > 0.3, "it does not look like a sky at all");
        let s = Spot { points: vec![[0.5, 0.5]], radius: 0.03, ..Default::default() };
        let m = sky_at(&p, &s).unwrap().expect("looked at closely");
        assert!(m.area() < 0.01, "{} of it is sky", m.area())
    }
}
