//! What lies before and behind the thing that a photo is of is out of focus, as with a lens that is open: the effect of film (`focus`), by how near things are in each photo.
//! How much is one number for a set; what is sharp is found in each of its photos, or lies where somebody pressed.
use super::*;

const KIND: &str = "focus";
pub(super) const NAMES: [&str; 3] = ["lens_blur", "lens_blur_focus", "lens_blur_blades"];
pub(super) fn is(k: &str) -> bool {
    NAMES.contains(&k)
}
/// Shapes of the aperture: its blades, 0 is round.
pub const BLADES: [i32; 6] = [0, 5, 6, 7, 8, 9];
/// f-number of none of it; all of it is f/1, and in between a step is as much of a stop everywhere.
const CLOSED: f32 = 32.0;
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blur {
    /// 0 to 100.
    pub amount: f32,
    /// What is sharp, in shares of the frame of the album; None: what stands out.
    pub at: Option<[f32; 2]>,
    pub blades: i32,
}
/// What effects do of it.
pub fn of(fx: &[Effect]) -> Blur {
    let Some((e, s)) = fx.iter().find(|e| e.kind == KIND && e.enabled).and_then(|e| Some((e, schemas::video_fx(KIND)?))) else { return Blur::default() };
    let f = |k: &str| s.find(k).map_or([0.0; 4], |i| e.params.get(s, i, Time::ZERO));
    let p = f("point");
    Blur { amount: (100.0 * (1.0 - f("aperture")[0].ln() / CLOSED.ln())).clamp(0.0, 100.0), at: (f("by")[0] == 0.0).then_some([p[0], p[1]]), blades: f("blades")[0] as i32 }
}
/// Of a photo, by itself or with its set.
pub fn now(p: &Project, c: &Clip) -> Blur {
    let set = p.groups.iter().find(|g| c.group != 0 && g.id == c.group).map(|g| of(&g.fx)).filter(|b| b.amount > 0.0);
    Some(of(&c.fx)).filter(|b| b.amount > 0.0).or(set).unwrap_or_default()
}
/// None: there is none.
pub(super) fn told(p: &Project, s: &Sequence, c: &Clip, m: &MediaItem) -> Option<Value> {
    let b = Some(now(p, c)).filter(|b| b.amount > 0.0)?;
    let [x, y, w, h] = part(s, c, m);
    let at = b.at.map(|q| [round(((q[0] - x) / w) as f64, 4), round(((q[1] - y) / h) as f64, 4)]);
    Some(json!({"amount": round(b.amount as f64, 1), "focus": at.map_or(json!("auto"), |a| json!(a)), "blades": b.blades}))
}
fn set(fx: &mut Vec<Effect>, id: Id, b: &Blur) -> Result<()> {
    if b.amount <= 0.0 {
        fx.retain(|e| e.kind != KIND);
        return Ok(());
    }
    let s = schemas::video_fx(KIND).context("there is no effect 'focus'")?;
    if !fx.iter().any(|e| e.kind == KIND) {
        let mut e = Effect::new(id, KIND);
        schemas::begin(KIND, &mut e.params);
        // (what is sharpened or gets grain afterwards lies over it; what was repaired is blurred with the rest)
        let at = fx.iter().take_while(|e| settings::of_effect(&e.kind) == Some("repair")).count();
        fx.insert(at, e)
    }
    let e = fx.iter_mut().find(|e| e.kind == KIND).context("effect")?;
    e.enabled = true;
    e.params.set_f(s, "aperture", CLOSED.powf(1.0 - b.amount / 100.0).clamp(1.0, CLOSED))?;
    // (a guess has no exact distances: what is about as near as what is sharp is sharp too)
    e.params.set_f(s, "deep", 10.0)?;
    e.params.set_f(s, "blades", b.blades as f32)?;
    // (the wall of a studio is no lamp)
    e.params.set_f(s, "boost", 0.0)?;
    e.params.set_f(s, "by", if b.at.is_some() { 0.0 } else { 2.0 })?;
    match b.at {
        Some(p) => e.params.set(s, "point", [p[0], p[1], 0.0, 0.0], None),
        None => { e.params.reset("point"); Ok(()) }
    }
}
/// `list`: photos that were asked for; those that are developed with one of them go along unless it is meant alone.
pub(super) fn put(p: &mut Project, list: &[Photo], alone: bool, v: &serde_json::Map<String, Value>) -> Result<()> {
    if !v.keys().any(|k| is(k)) {
        return Ok(());
    }
    let number = |k: &str| -> Result<Option<f64>> {
        match v.get(k) {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(0.0)),
            Some(x) => x.as_f64().or_else(|| x.as_str()?.trim().parse().ok()).map(Some).with_context(|| format!("{k}: {x} is no number")),
        }
    };
    let more = v.get("lens_blur").map(|x| values::more("lens_blur", x)).transpose()?.flatten();
    let (amount, blades) = (if more.is_some() { more } else { number("lens_blur")? }, number("lens_blur_blades")?);
    ensure!(more.is_some() || amount.is_none_or(|a| (0.0..=100.0).contains(&a)), "lens_blur {} is outside of 0..100", amount.unwrap_or(0.0));
    ensure!(blades.is_none_or(|b| b.fract() == 0.0 && BLADES.contains(&(b as i32))), "lens_blur_blades: 0 (round), 5, 6, 7, 8 or 9");
    let mut done = std::collections::HashSet::new();
    for (s, c0) in list {
        let set_of = if alone { 0 } else { c0.group };
        if set_of != 0 && !done.insert(set_of) {
            continue;
        }
        let at = match v.get("lens_blur_focus") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(t)) if t == "auto" => Some(None),
            Some(x) => {
                let q: Vec<f64> = x.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
                ensure!(q.len() == 2 && q.iter().all(|v| (0.0..=1.0).contains(v)), "lens_blur_focus: [x, y], 0..1 of what is seen of the photo, or auto");
                let m = p.media.get(&c0.media).with_context(|| format!("media:{}", c0.media))?;
                let [x, y, w, h] = part(s, c0, m);
                Some(Some([x + q[0] as f32 * w, y + q[1] as f32 * h]))
            }
        };
        let id = p.new_id();
        let fx = match set_of {
            0 => &mut p.clip_mut(s.id, c0.id)?.fx,
            g => &mut p.groups.iter_mut().find(|x| x.id == g).with_context(|| format!("no group:{g}"))?.fx,
        };
        let was = of(fx);
        ensure!(amount.is_some() || was.amount > 0.0, "lens_blur_focus, lens_blur_blades: there is no blur that they are of; lens_blur comes first");
        let amount = match more {
            // (so much more than each photo has)
            Some(m) => Some((was.amount as f64 + m).clamp(0.0, 100.0)),
            None => amount,
        };
        set(fx, id, &Blur { amount: amount.map_or(was.amount, |a| a as f32), at: at.unwrap_or(was.at), blades: blades.map_or(was.blades, |b| b as i32) })?
    }
    Ok(())
}
