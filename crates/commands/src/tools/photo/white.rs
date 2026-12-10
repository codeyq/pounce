//! The white balance of photos: as it was shot, found, that of a kind of light, or that with which a place has no colour. Camera RAW is developed for a light of so many
//! kelvin; what a camera made into a picture already is turned by the temperature and tint of its node. A set has one.
use super::*;
use std::sync::Arc;

/// Kinds of light: kelvin and tint, the distance from the light of a black body (3000 times that in the diagram of CIE 1960, + is magenta against green light).
/// The chromaticities are those of CIE 15:2018: D55, D65, D75, A and FL2; a flash has the nominal 5600 K of its tube.
pub const LIGHTS: [(&str, f32, f32); 6] = [("daylight", 5500.0, 10.0), ("cloudy", 6500.0, 10.0), ("shade", 7500.0, 9.0), ("tungsten", 2856.0, 0.0), ("fluorescent", 4230.0, 6.0), ("flash", 5600.0, 0.0)];
/// What `white_balance` can be beside a place.
pub fn names() -> Vec<&'static str> {
    ["as_shot", "auto"].into_iter().chain(LIGHTS.iter().map(|l| l.0)).collect()
}
#[derive(Clone, Debug, PartialEq)]
enum Asked {
    AsShot,
    Auto,
    Light(f32, f32),
    /// Of what is seen of the photo, 0 to 1 from its top left.
    Place([f64; 2]),
}
fn asked(x: &Value) -> Result<Asked> {
    let wrong = || format!("white_balance: {x} is none of {}, or [x, y] (a place that should have no colour, 0 to 1 of what is seen of the photo)", names().join(", "));
    if let Some(a) = x.as_array() {
        let v: Vec<f64> = a.iter().filter_map(Value::as_f64).collect();
        ensure!(v.len() == 2 && a.len() == 2 && v.iter().all(|v| (0.0..=1.0).contains(v)), "{}", wrong());
        return Ok(Asked::Place([v[0], v[1]]));
    }
    Ok(match x.as_str() {
        None if x.is_null() => Asked::AsShot,
        Some("as_shot") => Asked::AsShot,
        Some("auto") => Asked::Auto,
        Some(k) => LIGHTS.iter().find(|l| l.0 == k).map(|l| Asked::Light(l.1, l.2)).with_context(wrong)?,
        None => bail!("{}", wrong()),
    })
}
/// What a photo gets: how its RAW is developed (0 kelvin: as it was shot), and the temperature and tint of its node.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct White {
    raw: Option<[f32; 2]>,
    node: [f32; 2],
}
pub(super) struct Found {
    pub unit: Unit,
    pub white: White,
}
/// None where nothing is asked. A set is judged by the first of its photos that is named.
pub(super) fn find(app: &App, p0: &ProjectRef, list: &[Photo], alone: bool, x: Option<&Value>) -> Result<Vec<Found>> {
    let Some(x) = x else { return Ok(vec![]) };
    let want = asked(x)?;
    let all = units(p0, list, alone);
    let one = |i: usize| -> Result<(Option<White>, Vec<String>)> {
        let unit = &all[i];
        let m = p0.media.get(&unit.photos[0].1.media).context("media")?;
        let raw = m.is_raw_photo();
        let white = match (&want, raw) {
            (Asked::AsShot, _) => White { raw: raw.then_some([0.0, 0.0]), node: [0.0; 2] },
            (Asked::Light(k, t), true) => White { raw: Some([*k, *t]), node: [0.0; 2] },
            // (its camera chose one already: what light it had is not known)
            (Asked::Light(..), false) => return Ok((None, vec![])),
            (Asked::Auto, true) => White { raw: Some(by_itself(app, p0, unit, m)?), node: [0.0; 2] },
            (Asked::Place(at), true) => White { raw: Some(developed_for(app, p0, unit, &|s| s.off(*at))?), node: [0.0; 2] },
            (Asked::Auto, false) => White { raw: None, node: of_picture(&Seen::of(app, p0, unit, None)?)?.map(half) },
            (Asked::Place(at), false) => White { raw: None, node: Seen::of(app, p0, unit, None)?.off(*at)?.map(half) },
        };
        // (what a thread says of it is heard on that thread)
        Ok((Some(white), crate::value::take_warnings()))
    };
    let mut out = vec![];
    // a place is one of the first photo: the others get the light that it had there
    let n = if matches!(want, Asked::Place(_)) { 1 } else { all.len() };
    for (unit, (white, said)) in all.iter().zip(all_of(&Ctx::none(), n, "", &one)?) {
        said.into_iter().for_each(crate::value::warn);
        out.extend(white.map(|white| Found { unit: unit.clone(), white }))
    }
    if let Some(white) = out.first().map(|f| f.white) {
        let alike = |u: &&Unit| p0.media.get(&u.photos[0].1.media).is_some_and(|m| m.is_raw_photo() == white.raw.is_some());
        out.extend(all.iter().skip(n).filter(alike).map(|unit| Found { unit: unit.clone(), white }))
    }
    ensure!(!out.is_empty(), "white_balance: {x} is of camera RAW. These photos were balanced by their camera: as_shot, auto, or [x, y] of a place that should have no colour");
    Ok(out)
}
/// Camera RAW is developed for the light that its camera saw: its own, or the one that its set was given when it was made (that of one of its photos).
pub fn as_shot(p: &Project, c: &Clip) -> bool {
    let Some(m) = p.media.get(&c.media) else { return true };
    let r = m.decode.raw;
    // what its set was given is written there since sets keep it (of others their photos say it)
    if let Some([k, t]) = p.groups.iter().find(|g| c.group != 0 && g.id == c.group).and_then(|g| g.white) {
        return r.kelvin == 0 || (k - r.kelvin as f32).abs() < 1.0 && (t - r.tint as f32 / 10.0).abs() < 0.1;
    }
    let is = |w: &Shot| (w.0 - r.kelvin as f64).abs() < 1.0 && (w.1 - r.tint as f64 / 10.0).abs() < 0.1;
    r.kelvin == 0 || shot(m).is_some_and(|w| is(&w)) || c.group != 0 && of_set(p, c.group, &is)
}
/// The light that a camera saw: kelvin and tint.
type Shot = (f64, f64);
fn shot(m: &MediaItem) -> Option<Shot> {
    let n = |k: &str| m.info.meta.get(k).and_then(|t| t.parse::<f64>().ok());
    Some((n("raw.kelvin")?, n("raw.tint").unwrap_or(0.0)))
}
/// One of the photos of a set was shot in this light. It is asked of every photo that is seen, so it is found out once for all of them, as their albums are now.
fn of_set(p: &Project, group: Id, is: &dyn Fn(&Shot) -> bool) -> bool {
    type Known = (Vec<SequenceRef>, std::collections::HashMap<Id, Vec<Shot>>);
    thread_local!(static KNOWN: std::cell::RefCell<Known> = Default::default());
    KNOWN.with_borrow_mut(|k| {
        if !(albums(p).count() == k.0.len() && albums(p).zip(&k.0).all(|(a, b)| Arc::ptr_eq(a, b))) {
            let mut sets = std::collections::HashMap::<Id, Vec<Shot>>::new();
            for c in albums(p).flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).filter(|c| c.group != 0) {
                if let Some(w) = p.media.get(&c.media).and_then(|m| shot(m)) {
                    let v = sets.entry(c.group).or_default();
                    if !v.contains(&w) {
                        v.push(w)
                    }
                }
            }
            *k = (albums(p).cloned().collect(), sets)
        }
        k.1.get(&group).is_some_and(|v| v.iter().any(is))
    })
}
/// Temperature and tint of camera RAW as they are now: what was chosen, else what its camera saw.
pub fn now(m: &MediaItem) -> [f64; 2] {
    let r = m.decode.raw;
    let (k, t) = shot(m).unwrap_or((5500.0, 0.0));
    if r.kelvin == 0 { [k, t] } else { [r.kelvin as f64, r.tint as f64 / 10.0] }
}
/// Mired of the light that camera RAW is developed for, and its tint, for one of the temperature and tint of a node (`pn_render::grade::balance_matrix`).
const OF_NODE: [f64; 2] = [-0.75, 1.0 / 1.5];
/// Temperature and tint that are asked of camera RAW as they are of a picture (`temp`, `tint`: so much warmer, so much more magenta than it was shot) are those that it is developed for:
/// the Photo page shows these, and whoever looks at it goes on from there. None: nothing of it is asked, or a picture is among them, and all of them get it alike, in their nodes.
pub(super) fn developed(p: &Project, list: &[Photo], v: &serde_json::Map<String, Value>) -> Result<Option<serde_json::Map<String, Value>>> {
    let both = [("temp", "raw_temperature"), ("tint", "raw_tint")];
    if !both.iter().any(|k| v.contains_key(k.0)) || !list.iter().all(|x| p.media.get(&x.1.media).is_some_and(|m| m.is_raw_photo())) {
        return Ok(None);
    }
    let mut o = v.clone();
    for (k, raw) in both {
        let Some(x) = o.remove(k) else { continue };
        let x = match values::By::of(k, Some(&x))? {
            None => Value::Null,
            // (a white balance that is asked for with it comes first)
            Some(b) => match b.said().filter(|_| !v.contains_key("white_balance")) {
                Some(n) => json!({"than_shot": n}),
                None => json!({"than_now": b.added().or(b.said())}),
            },
        };
        // (one in kelvin that is named beside it has the last word)
        o.entry(raw).or_insert(x);
    }
    Ok(Some(o))
}
/// A value of its development, or how much more of it: {add: 300}. Without one it is as it came in: a set (`came`) has a white balance from then on.
pub(super) fn more(m: &MediaItem, k: &str, x: &Value, came: Option<[f32; 2]>) -> Result<Value> {
    match (k, came) {
        ("raw_temperature", Some([t, _])) if x.is_null() => return Ok(json!(t)),
        ("raw_tint", Some([_, t])) if x.is_null() => return Ok(json!(t)),
        _ => (),
    }
    // (what `developed` says)
    let than = |from: &str| x.get(from).and_then(Value::as_f64);
    if let Some(n) = than("than_shot").or(than("than_now")) {
        let shot = came.map(|c| c.map(f64::from)).or(shot(m).map(|w| [w.0, w.1])).unwrap_or([5500.0, 0.0]);
        let [kelvin, tint] = if than("than_now").is_some() { now(m) } else { shot };
        return Ok(match k {
            "raw_temperature" => json!((1e6 / (1e6 / kelvin + n * OF_NODE[0]).max(20.0)).clamp(2000.0, 50_000.0).round()),
            _ => json!(round((tint + n * OF_NODE[1]).clamp(-150.0, 150.0), 1)),
        });
    }
    match k {
        "raw_temperature" => values::from(k, x, now(m)[0], (2000.0, 50_000.0)),
        "raw_tint" => values::from(k, x, now(m)[1], (-150.0, 150.0)),
        _ => Ok(x.clone()),
    }
}
fn half(v: f64) -> f32 {
    ((v * 2.0).round() / 2.0) as f32
}
pub(super) fn put(p: &mut Project, f: &Found) -> Result<()> {
    if let Some([k, t]) = f.white.raw {
        for x in &f.unit.photos {
            let m = p.media_mut(x.1.media)?;
            // (a JPEG beside its RAW has nothing to develop)
            if m.is_raw_photo() {
                decode::set_json(m, "raw_temperature", &json!(k))?;
                if k > 0.0 {
                    decode::set_json(m, "raw_tint", &json!(t))?
                }
            }
        }
    }
    let [t, q] = f.white.node.map(|v| json!(v));
    let (temp, tint) = ("temp".to_string(), "tint".to_string());
    f.unit.look(p, &[(&temp, &t), (&tint, &q)])
}
pub(super) fn said(f: &Found) -> Value {
    let mut o = json!({"photos": f.unit.photos.iter().map(|x| cid(x.1.id)).collect::<Vec<_>>()});
    match f.white.raw {
        Some([0.0, _]) => o["white"] = json!("as_shot"),
        Some([k, t]) => (o["kelvin"], o["tint"]) = (json!(k), json!(round(t as f64, 1))),
        None => (o["temp"], o["tint"]) = (json!(f.white.node[0]), json!(f.white.node[1])),
    }
    o
}
/// What Auto gave the white balance of a photo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gave {
    /// It stays as it was shot.
    AsShot,
    /// Camera RAW, developed for so many kelvin and that tint.
    Raw(f32, f32),
    /// The temperature and tint of the node of a picture that its camera made.
    Node(f32, f32),
}
/// Photos whose white balance Auto gave, whoever asked for it (a person, a script, an agent), by project and clip, with the step of the history after which they had it:
/// the Photo page says Auto while they have that still. It is of this run of the program: a project that is opened again says what it holds.
#[derive(Default)]
pub struct Autos(parking_lot::Mutex<std::collections::HashMap<String, std::collections::HashMap<Id, (Gave, usize)>>>);
impl Autos {
    /// What it gave a photo, at this step of the history (one that was undone gave nothing).
    pub fn gave(&self, p: &Project, clip: Id, step: usize) -> Option<Gave> {
        self.0.lock().get(p.uuid.as_str())?.get(&clip).filter(|g| step >= g.1).map(|g| g.0)
    }
    /// Something else is chosen for it.
    pub fn forget(&self, p: &Project, clip: Id) {
        if let Some(all) = self.0.lock().get_mut(p.uuid.as_str()) {
            all.remove(&clip);
        }
    }
    /// After `photo op=edit` with these values.
    pub(super) fn after(&self, app: &App, values: &serde_json::Map<String, Value>, found: &[Found], photos: &[&Photo]) {
        let (p, step) = (app.project(), app.engine.doc.position().0);
        if values.get("white_balance").is_some_and(|x| x == "auto") {
            let mut all = self.0.lock();
            let all = all.entry(p.uuid.clone()).or_default();
            for f in found {
                let gave = match (f.white.raw, f.white.node) {
                    (Some([0.0, _]), _) => Gave::AsShot,
                    (Some([k, t]), _) => Gave::Raw(k, t),
                    (None, [t, q]) => Gave::Node(t, q),
                };
                f.unit.photos.iter().for_each(|x| {
                    all.insert(x.1.id, (gave, step));
                })
            }
        } else if ["white_balance", "raw_temperature", "raw_tint", "temp", "tint"].iter().any(|k| values.contains_key(*k)) && app.engine.doc.gesture_base().is_none() {
            // (what is only tried out while a list is open is not chosen yet)
            photos.iter().for_each(|x| self.forget(&p, x.1.id))
        }
    }
}
/// Temperature and tint that the automatic balance would give it.
fn judged(s: &Seen) -> Result<[f64; 2]> {
    let b = crate::balance::judge(&s.light(), s.w as usize, s.space.gamut);
    Ok([b.temp as f64, b.tint as f64])
}
/// The same of a picture that a camera made: a strong cast is taken out of it, a little one as far as something in it is grey. One that stays as it is says why.
fn of_picture(s: &Seen) -> Result<[f64; 2]> {
    use super::cast::Cast;
    let to = s.space.gamut.to(pn_color::Gamut::Rec709);
    let light: Vec<[f32; 3]> = s.light().iter().map(|c| to.apply(c.map(|v| v as f64)).map(|v| v as f32)).collect();
    let cast = Cast::of(&light, s.w as usize);
    if let Cast::Strong(c) = cast {
        return Ok(pickers::neutral(s.space.gamut, pn_color::Gamut::Rec709.to(s.space.gamut).apply([c[0].exp2(), 1.0, c[1].exp2()]), 200.0));
    }
    let v = judged(s)?;
    if v.map(half) == [0.0; 2] {
        let why = if cast == Cast::Light { "the light in the photo is coloured (a sunset, a candle, a stage)" } else { "no colour cast is seen in the photo" };
        crate::value::warn(format!("white_balance: {why}; it stays as it is"))
    }
    Ok(v)
}
/// How surely something has to be grey, and how much of the photo that is.
const SURE: f32 = 0.08;
const SOME: usize = 300;
/// Kelvin and tint (0: as it was shot) that camera RAW is developed for by itself: what is grey in it as it was shot, with a cast, has none then. It is looked for once:
/// of a photo that was developed for another light something else looks grey, and from one to the next it would go anywhere.
fn by_itself(app: &App, p0: &ProjectRef, unit: &Unit, m: &MediaItem) -> Result<[f32; 2]> {
    let first = shot(m).map(|(k, t)| [1e6 / k.max(1.0), t]);
    let s = Seen::of(app, p0, unit, first)?;
    let light = s.light();
    let b = crate::balance::judge(&light, s.w as usize, s.space.gamut);
    let none = |why: &str| {
        crate::value::warn(format!("white_balance: {why}; it stays as it was shot"));
        Ok([0.0; 2])
    };
    if b.confidence < SURE {
        return none("nothing in the photo is surely grey");
    }
    let to = pn_render::grade::balance_matrix(s.space.gamut, 0.0, -b.cast[0] / 0.75, -b.cast[1]);
    let luma = s.space.gamut.luma();
    let lit = |c: &[f32; 3]| (0..3).map(|k| luma[k] * c[k] as f64).sum::<f64>();
    let mut bright: Vec<f64> = light.iter().map(lit).collect();
    let n = bright.len() * 98 / 100;
    let top = *bright.select_nth_unstable_by(n.min(light.len() - 1), f64::total_cmp).1;
    // (what is clipped has no colour, and what is dark that of noise)
    let grey: Vec<usize> = (0..light.len())
        .filter(|i| {
            let c = to.apply(light[*i].map(|v| v as f64));
            let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let y = lit(&light[*i]);
            y > 0.02 && y < top && hi - lo < 0.1 * hi
        })
        .collect();
    if grey.len() < SOME {
        return none("hardly anything in the photo is grey");
    }
    let left = |s: &Seen| -> Result<[f64; 2]> {
        let l = s.light();
        let sum = grey.iter().filter_map(|i| l.get(*i)).fold([0f64; 3], |a, c| std::array::from_fn(|k| a[k] + c[k] as f64));
        Ok(pickers::neutral(s.space.gamut, sum.map(|v| v / grey.len() as f64), 200.0))
    };
    // (as far as it is sure)
    let (all, k) = (left(&s)?, (b.confidence as f64 * 1.6).min(1.0));
    let stays = all.map(|v| v * (1.0 - k));
    developed_for(app, p0, unit, &|s| left(s).map(|v| [v[0] - stays[0], v[1] - stays[1]]))
}
/// Kelvin and tint for which camera RAW is developed so that nothing is left to turn. `left`: temperature and tint that a developed picture still asks for.
fn developed_for(app: &App, p0: &ProjectRef, unit: &Unit, left: &dyn Fn(&Seen) -> Result<[f64; 2]>) -> Result<[f32; 2]> {
    let m = p0.media.get(&unit.photos[0].1.media).context("media")?;
    let says = |k: &str| m.info.meta.get(k).and_then(|t| t.parse::<f64>().ok());
    let kelvin = says("raw.kelvin").filter(|k| (2000.0..=50_000.0).contains(k)).unwrap_or(5500.0);
    // mired and tint: what is left falls by about so much of each
    let mut v = [1e6 / kelvin, says("raw.tint").unwrap_or(0.0)];
    let mut j = [[1.0 / 0.75, 0.0], [0.0, -1.5]];
    let at = |v: [f64; 2]| left(&Seen::of(app, p0, unit, Some(v))?);
    let mut e = at(v)?;
    let mut best = (e[0].hypot(e[1]), v);
    for _ in 0..5 {
        if best.0 < 0.5 {
            break;
        }
        let det: f64 = j[0][0] * j[1][1] - j[0][1] * j[1][0];
        ensure!(det.abs() > 1e-6, "no white balance takes the colour out of that place");
        let d = [-(e[0] * j[1][1] - e[1] * j[0][1]) / det, -(e[1] * j[0][0] - e[0] * j[1][0]) / det];
        let to = [(v[0] + d[0].clamp(-120.0, 120.0)).clamp(20.0, 500.0), (v[1] + d[1].clamp(-60.0, 60.0)).clamp(-150.0, 150.0)];
        let d = [to[0] - v[0], to[1] - v[1]];
        let n = d[0] * d[0] + d[1] * d[1];
        if n < 1e-6 {
            break;
        }
        let now = at(to)?;
        // what the step did and what was foretold
        for r in 0..2 {
            let off = now[r] - e[r] - (j[r][0] * d[0] + j[r][1] * d[1]);
            (0..2).for_each(|c| j[r][c] += off * d[c] / n)
        }
        (v, e) = (to, now);
        if e[0].hypot(e[1]) < best.0 {
            best = (e[0].hypot(e[1]), v)
        }
    }
    if best.0 > 4.0 {
        crate::value::warn("the colour of that place is farther than white balance reaches: it is taken out as far as it goes".into())
    }
    Ok([((1e6 / best.1[0]) / 10.0).round() as f32 * 10.0, best.1[1].round() as f32])
}

// ------------------------------------------------------------------ photos that are judged together
/// Photos whose look is one: those of a set, or one by itself. The first is the one that is looked at.
#[derive(Clone)]
pub(super) struct Unit {
    pub photos: Vec<Photo>,
    /// The group that keeps the look; 0 = the photo.
    pub group: Id,
}
pub(super) fn units(p: &Project, list: &[Photo], alone: bool) -> Vec<Unit> {
    let mut out: Vec<Unit> = vec![];
    for x in list {
        let group = if alone { 0 } else { x.1.group };
        match out.iter_mut().find(|u| group != 0 && u.group == group) {
            Some(u) => u.photos.push(x.clone()),
            None => out.push(Unit { photos: vec![x.clone()], group }),
        }
    }
    for u in out.iter_mut().filter(|u| u.group != 0) {
        let mates = sets::mates(p, &u.photos);
        u.photos.extend(mates)
    }
    out
}
impl Unit {
    /// Values of its look.
    pub fn look(&self, p: &mut Project, values: &[(&String, &Value)]) -> Result<()> {
        let (s, c) = &self.photos[0];
        if self.group != 0 {
            return sets::set_shared(p, s.id, self.group, values);
        }
        ed::mutate_grade(p, s.id, c.id, |g| {
            let n = g.nodes.iter_mut().find(|n| n.kind == NodeType::Corrector).context("the grade has no corrector")?;
            values.iter().try_for_each(|(k, x)| values::set(n, k, x))
        })
    }
}
/// What reaches the look of a photo, without bars beside it, in the space that its node works in.
pub(super) struct Seen {
    pub px: Vec<[f32; 3]>,
    pub w: u32,
    pub h: u32,
    pub space: pn_color::ColorSpace,
}
/// Longest side of the pictures that are judged.
const SIDE: u32 = 640;
impl Seen {
    /// `raw`: developed for another light (mired, tint).
    pub fn of(app: &App, p0: &ProjectRef, unit: &Unit, raw: Option<[f64; 2]>) -> Result<Seen> {
        let (s, c) = &unit.photos[0];
        let mut p = Project::clone(p0);
        let m = p.media_mut(c.media)?;
        if let Some([mired, tint]) = raw {
            (m.decode.raw.kelvin, m.decode.raw.tint) = ((1e6 / mired).round().clamp(2000.0, 50_000.0) as u16, (tint * 10.0).round() as i16)
        }
        if m.is_raw_photo() {
            m.decode.raw.reduce = 4
        }
        let m = m.clone();
        let p: ProjectRef = Arc::new(p);
        let node = c.grade.as_ref().and_then(|g| g.nodes.iter().find(|n| n.kind == NodeType::Corrector)).map_or(0, |n| n.id);
        let q = crate::part::part(&p, s, c.id, s.rate.snap_down(moment(s, c)), node, true, |g| match unit.group {
            0 => crate::part::graph_input(g, node),
            _ if g.output == 0 => crate::part::graph_input(g, 0),
            // what its set does comes after all that is its own
            _ => g.clone(),
        })
        .context("there is no picture to judge")?;
        let [x, y, w, h] = part(s, c, &m);
        let k = SIDE as f32 / (w * s.width as f32).max(h * s.height as f32);
        let (fw, fh) = (((s.width as f32 * k).round() as u32).clamp(2, 4096), ((s.height as f32 * k).round() as u32).clamp(2, 4096));
        let all = q.pixels(&app.engine, fw, fh)?;
        let cut = |at: f32, len: f32, n: u32| (((at * n as f32).ceil() as u32).min(n - 1), (((at + len) * n as f32).floor() as u32).clamp(1, n));
        let ((x0, x1), (y0, y1)) = (cut(x, w, fw), cut(y, h, fh));
        ensure!(x1 > x0 && y1 > y0, "there is no picture to judge");
        let px = (y0..y1).flat_map(|r| all[(r * fw + x0) as usize..(r * fw + x1) as usize].iter().copied()).collect();
        Ok(Seen { px, w: x1 - x0, h: y1 - y0, space: q.space })
    }
    /// In linear light.
    pub fn light(&self) -> Vec<[f32; 3]> {
        self.px.iter().map(|c| c.map(|v| self.space.tf.decode(v as f64) as f32)).collect()
    }
    /// Temperature and tint with which a place has no colour.
    fn off(&self, at: [f64; 2]) -> Result<[f64; 2]> {
        let l = pickers::light(&self.px, (self.w, self.h), at, 0.02, self.space).context("there is no picture at that place")?;
        let y: f64 = (0..3).map(|k| self.space.gamut.luma()[k] * l[k]).sum();
        ensure!(l.iter().all(|v| *v > 1e-5) && y > 0.004, "that place is too dark to say what colour the light has (under 0.4 % of white)");
        Ok(pickers::neutral(self.space.gamut, l, 200.0))
    }
}
