//! A look over a photo, with an amount: one of Pounce's own or a LUT file. It is part of how a recording is shown, of which every photo has its own: those of a set get
//! the same. What is made for a finished picture is laid over it; what expects light (film stocks, LUTs of cameras) makes the picture in place of Pounce's rendering.
use super::white::units;
use super::*;
use pn_model::PipelineMode;

pub(super) fn is(k: &str) -> bool {
    matches!(k, "look" | "look_amount")
}
/// The look of a photo ("" = none) and how much of it there is, 0 to 1.
pub fn now(c: &Clip) -> (String, f32) {
    let Some(p) = c.grade.as_ref().map(|g| &g.pipeline) else { return (String::new(), 1.0) };
    match p.mode {
        _ if !p.look.is_empty() => (p.look.clone(), p.look_mix),
        // (a camera profile is no look: `profile`)
        PipelineMode::Lut if !pn_color::dcp::is(&p.lut) => (p.lut.clone(), p.lut_mix),
        _ => (String::new(), 1.0),
    }
}
/// It is fed with light, not with a finished picture.
fn light(look: &str) -> bool {
    !look.is_empty() && crate::look_space::expects(look).is_some_and(|s| s != "rec709")
}
fn lay(p: &mut ColorPipeline, look: &str) {
    let profile = p.mode == PipelineMode::Lut && pn_color::dcp::is(&p.lut);
    *p = match light(look) {
        // over what a camera profile made
        false if profile => ColorPipeline { look: look.into(), look_mix: 1.0, ..p.clone() },
        true => ColorPipeline { mode: PipelineMode::Lut, lut: look.into(), hdr: p.hdr, ..Default::default() },
        false => ColorPipeline { look: look.into(), hdr: p.hdr, ..Default::default() },
    }
}
pub(super) fn put(p: &mut Project, list: &[Photo], alone: bool, v: &serde_json::Map<String, Value>) -> Result<()> {
    if !v.keys().any(|k| is(k)) {
        return Ok(());
    }
    let look = match v.get("look") {
        None => None,
        Some(Value::Null) => Some(String::new()),
        Some(x) => Some(color::lut_id(x.as_str().context("look: the id of a look (clean_cinema), a LUT file, or an empty text for none")?)?),
    };
    let amount = v.get("look_amount");
    let a = values::By::of("look_amount", amount)?.and_then(values::By::said);
    ensure!(a.is_none_or(|a| (0.0..=200.0).contains(&a)), "look_amount {} is outside of 0..200", a.unwrap_or(0.0));
    // (of several photos those that have a look)
    let some = look.is_none() && list.iter().any(|x| !now(&x.1).0.is_empty());
    for u in units(p, list, alone) {
        for (s, c) in &u.photos {
            // what expects light takes the place of a camera profile: there is one that makes the picture
            if look.as_ref().is_some_and(|l| light(l)) && let profile::Profile::File(_) = p.seq(s.id).and_then(|s| s.clip(c.id)).map_or(profile::Profile::Neutral, |c| profile::now(c).0) {
                let to = if sets::has(c, sets::START).is_some() { profile::Profile::Camera } else { profile::Profile::Neutral };
                profile::begin(p, s.id, c.id, &to)?
            }
            ed::mutate_grade(p, s.id, c.id, |g| {
                // (another look begins with all of it)
                if let Some(l) = look.as_ref().filter(|l| now(c).0 != **l) {
                    lay(&mut g.pipeline, l)
                }
                if let Some(x) = amount {
                    let q = &mut g.pipeline;
                    if some && now(c).0.is_empty() {
                        return Ok(());
                    }
                    let a = values::from("look_amount", x, now(c).1 as f64 * 100.0, (0.0, 200.0))?.as_f64().unwrap_or(100.0) as f32 / 100.0;
                    ensure!(!q.look.is_empty() || q.mode == PipelineMode::Lut && !pn_color::dcp::is(&q.lut), "look_amount: '{}' has no look", c.name);
                    if q.look.is_empty() { q.lut_mix = a } else { q.look_mix = a }
                }
                Ok(())
            })?
        }
    }
    Ok(())
}
