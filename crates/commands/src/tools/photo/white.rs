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
            (Asked::Auto, true) => White { raw: Some(developed_for(app, p0, unit, &judged)?), node: [0.0; 2] },
            (Asked::Place(at), true) => White { raw: Some(developed_for(app, p0, unit, &|s| s.off(*at))?), node: [0.0; 2] },
            (Asked::Auto, false) => White { raw: None, node: judged(&Seen::of(app, p0, unit, None)?)?.map(half) },
            (Asked::Place(at), false) => White { raw: None, node: Seen::of(app, p0, unit, None)?.off(*at)?.map(half) },
        };
        // (what a thread says of it is heard on that thread)
        Ok((Some(white), crate::value::take_warnings()))
    };
    let mut out = vec![];
    for (unit, (white, said)) in all.iter().zip(all_of(&Ctx::none(), all.len(), "", &one)?) {
        said.into_iter().for_each(crate::value::warn);
        out.extend(white.map(|white| Found { unit: unit.clone(), white }))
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
/// Temperature and tint that the automatic balance would give it.
fn judged(s: &Seen) -> Result<[f64; 2]> {
    let b = crate::balance::judge(&s.light(), s.w as usize, s.space.gamut);
    Ok([b.temp as f64, b.tint as f64])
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
